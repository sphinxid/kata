//! E-mail messages: how they are written, and sending them through the mail server of the user.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use kata_model::Document;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::IoError;

/// How the way to the mail server is protected.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MailSecurity {
    /// An open connection that is then encrypted, mostly at port 587
    #[default]
    StartTls,
    /// Encrypted from the start, mostly at port 465
    Tls,
    /// Only for servers in the own network
    None,
}

/// The mail account of the user. Its password is not part of it, so that it is never kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MailAccount {
    pub name: String,
    pub address: String,
    pub server: String,
    pub port: u16,
    pub security: MailSecurity,
    pub user: String,
}

impl Default for MailAccount {
    fn default() -> Self {
        Self {
            name: String::new(),
            address: String::new(),
            server: String::new(),
            port: 587,
            security: MailSecurity::StartTls,
            user: String::new(),
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MailBody {
    /// The document is the message, with its formats and pictures.
    #[default]
    Html,
    /// Only its text
    Text,
    /// The document is a Word file attached to the message.
    Attachment,
}

/// The addresses in a cell of a list, such as `Jane <jane@example.org>; joe@example.org`.
pub fn mail_addresses(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for one in text.split([';', ',']).map(str::trim) {
        let one = match (one.rfind('<'), one.strip_suffix('>')) {
            (Some(start), Some(_)) => one[start + 1..one.len() - 1].trim(),
            _ => one,
        };
        let one = one.strip_prefix("mailto:").unwrap_or(one);
        if one.is_empty() {
            continue;
        }
        let good = |c: char| c.is_ascii_graphic() && !"<>()[]\\\"`".contains(c);
        let fits = one.split_once('@').is_some_and(|(name, place)| {
            !name.is_empty()
                && !place.contains('@')
                && !place.starts_with(['.', '-'])
                && place
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-".contains(c))
                && !place.is_empty()
        });
        if !fits || !one.chars().all(good) || one.starts_with('-') {
            return Err(format!("\u{201C}{one}\u{201D} is not an e-mail address"));
        }
        // Names that contain a comma leave something that is no address in front.
        out.push(one.to_string());
    }
    Ok(out)
}

/// A name or a subject in a header, where only ASCII is allowed.
fn header_text(text: &str) -> String {
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let text = text.trim();
    if text.is_ascii() && text.len() < 60 && !text.contains("=?") {
        return text.to_string();
    }
    let mut out = String::new();
    let mut part = String::new();
    let mut close = |part: &mut String| {
        if !part.is_empty() {
            let gap = if out.is_empty() { "" } else { "\r\n " };
            let _ = write!(out, "{gap}=?UTF-8?B?{}?=", STANDARD.encode(&*part));
            part.clear();
        }
    };
    for c in text.chars() {
        if part.len() + c.len_utf8() > 42 {
            close(&mut part);
        }
        part.push(c);
    }
    close(&mut part);
    out
}

/// Bytes as lines of base64.
fn lines64(bytes: &[u8]) -> String {
    let text = STANDARD.encode(bytes);
    let mut out = String::with_capacity(text.len() + text.len() / 38 + 2);
    for line in text.as_bytes().chunks(76) {
        out.push_str(std::str::from_utf8(line).unwrap_or_default());
        out.push_str("\r\n");
    }
    out
}

fn part(kind: &str, more: &str, bytes: &[u8]) -> String {
    format!(
        "Content-Type: {kind}\r\nContent-Transfer-Encoding: base64\r\n{more}\r\n{}",
        lines64(bytes)
    )
}

fn multipart(kind: &str, edge: &str, parts: &[String]) -> String {
    let mut out = format!("Content-Type: multipart/{kind}; boundary=\"{edge}\"\r\n\r\n");
    for part in parts {
        let _ = write!(out, "--{edge}\r\n{part}\r\n");
    }
    let _ = write!(out, "--{edge}--\r\n");
    out
}

/// Takes the pictures out of a page, as programs for mail do not show those within the text.
/// They become parts of the message that the page points to.
fn without_pictures(html: &str, id: &str) -> (String, Vec<String>) {
    const START: &str = "src=\"data:";
    let mut out = String::with_capacity(html.len());
    let mut pictures = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(START) {
        let (before, after) = rest.split_at(at);
        let data = &after[START.len()..];
        let Some(end) = data.find('"') else { break };
        out.push_str(before);
        let picture = data[..end].split_once(";base64,");
        let picture = picture.and_then(|(kind, d)| Some((kind, STANDARD.decode(d).ok()?)));
        if let Some((kind, bytes)) = picture {
            let name = format!("picture{}.{id}", pictures.len() + 1);
            let _ = write!(out, "src=\"cid:{name}\"");
            let more = format!("Content-ID: <{name}>\r\nContent-Disposition: inline\r\n");
            pictures.push(part(kind, &more, &bytes));
        } else {
            out.push_str(&after[..=START.len() + end]);
        }
        rest = &data[end + 1..];
    }
    out.push_str(rest);
    (out, pictures)
}

/// Writes a message. `date` is as in `Thu, 31 Dec 2026 10:00:00 +0000`. A `draft` opens in
/// programs for mail so that it can be sent from there.
pub fn mail_message(
    from: &MailAccount,
    to: &[String],
    subject: &str,
    doc: &Document,
    (body, name): (MailBody, &str),
    date: &str,
    draft: bool,
) -> Result<Vec<u8>, IoError> {
    let docx = match body {
        MailBody::Attachment => Some(kata_ooxml::write_docx_bytes(doc)?),
        _ => None,
    };
    let mut hash = Sha256::new();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    hash.update(now.map_or(0, |d| d.as_nanos()).to_le_bytes());
    for text in to.iter().map(String::as_str).chain([subject, date]) {
        hash.update(text.as_bytes());
    }
    let mut id = String::new();
    for b in &hash.finalize()[..12] {
        let _ = write!(id, "{b:02x}");
    }

    let mut out = String::new();
    if !from.address.is_empty() {
        let name = header_text(&from.name);
        let _ = match name.as_str() {
            "" => write!(out, "From: {}\r\n", from.address),
            name if name.starts_with("=?") => write!(out, "From: {name} <{}>\r\n", from.address),
            name => {
                let name = name.replace(['\\', '"'], "'");
                write!(out, "From: \"{name}\" <{}>\r\n", from.address)
            }
        };
        let place = from.address.rsplit('@').next().unwrap_or("localhost");
        let _ = write!(out, "Message-ID: <{id}@{place}>\r\n");
    }
    let _ = write!(
        out,
        "To: {}\r\nSubject: {}\r\nDate: {date}\r\nMIME-Version: 1.0\r\n",
        to.join(",\r\n "),
        header_text(subject)
    );
    if draft {
        out.push_str("X-Unsent: 1\r\n");
    }
    let text = |text: &str| {
        let lines = text.replace("\r\n", "\n").replace('\n', "\r\n");
        part("text/plain; charset=utf-8", "", lines.as_bytes())
    };
    out.push_str(&match (body, docx) {
        (MailBody::Html, _) => {
            let (page, pictures) = without_pictures(&crate::export_html(doc), &id);
            let page = part("text/html; charset=utf-8", "", page.as_bytes());
            let page = if pictures.is_empty() {
                page
            } else {
                let mut parts = vec![page];
                parts.extend(pictures);
                multipart("related", &format!("b-{id}"), &parts)
            };
            let plain = text(&crate::export_plain_text(doc));
            multipart("alternative", &format!("a-{id}"), &[plain, page])
        }
        (MailBody::Attachment, Some(docx)) => {
            let plain: String = name
                .chars()
                .map(|c| match c {
                    c if c.is_ascii_alphanumeric() || " -_.()".contains(c) => c,
                    _ => '_',
                })
                .collect();
            let mut whole = String::new();
            for b in name.bytes() {
                let _ = match b {
                    b if b.is_ascii_alphanumeric() || b"-_.".contains(&b) => {
                        write!(whole, "{}", char::from(b))
                    }
                    b => write!(whole, "%{b:02X}"),
                };
            }
            let more = format!(
                "Content-Disposition: attachment; filename=\"{plain}\";\r\n filename*=UTF-8''{whole}\r\n"
            );
            let kind = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
            let parts = [text(""), part(kind, &more, &docx)];
            multipart("mixed", &format!("m-{id}"), &parts)
        }
        _ => text(&crate::export_plain_text(doc)),
    });
    Ok(out.into_bytes())
}

/// A file that only the user can read, and which goes when it is not needed any more.
struct Passing(PathBuf);

impl Passing {
    fn new(bytes: &[u8]) -> std::io::Result<Self> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let nonce = now.map_or(0, |d| d.as_nanos());
        let name = format!("kata-message-{}-{nonce}.eml", std::process::id());
        let path = std::env::temp_dir().join(name);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&path)?;
        let passing = Self(path);
        file.write_all(bytes)?;
        Ok(passing)
    }
}

impl Drop for Passing {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Says why an account cannot be used to send anything.
pub fn check_account(account: &MailAccount, password: &str) -> Result<(), String> {
    if mail_addresses(&account.address)?.len() != 1 {
        return Err("Type your own e-mail address".into());
    }
    let good = |c: char| c.is_ascii_alphanumeric() || ".-:[]".contains(c);
    if account.server.is_empty() || !account.server.chars().all(good) {
        return Err("Type the name of the mail server, such as smtp.example.org".into());
    }
    if account.port == 0 {
        return Err("The port is not right".into());
    }
    if account.security == MailSecurity::None && !password.is_empty() {
        return Err("A password would be readable on the way without encryption".into());
    }
    if account.user.contains(':') {
        return Err("The user name cannot have a colon".into());
    }
    if account.user.is_empty() && !password.is_empty() {
        return Err("Type the user name too".into());
    }
    Ok(())
}

/// Sends one message. This waits for the server.
pub fn send_mail(
    account: &MailAccount,
    password: &str,
    to: &[String],
    message: &[u8],
) -> Result<(), String> {
    check_account(account, password)?;
    let file = Passing::new(message).map_err(|e| format!("The message could not be kept: {e}"))?;
    let settings = settings_for(account, password, to, &file.0);
    let mut command = Command::new("curl");
    // Not the settings of the user, and nothing secret where other programs see it
    command.args(["-q", "--config", "-"]);
    let started = kata_primitives::without_console(&mut command)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = started.map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            "The program \u{201C}curl\u{201D} is needed to send mail and is not there".to_string()
        }
        _ => format!("\u{201C}curl\u{201D} did not start: {e}"),
    })?;
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(settings.as_bytes());
    }
    let done = child.wait_with_output().map_err(|e| e.to_string())?;
    if done.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&done.stderr);
    let said = said.lines().next().unwrap_or("").trim();
    let said = said.split_once(") ").map_or(said, |s| s.1);
    Err(match done.status.code() {
        Some(6) => format!("The mail server {} was not found", account.server),
        Some(7) => format!("The mail server {} does not answer", account.server),
        Some(28) => "The mail server took too long".into(),
        Some(35 | 60 | 64) => format!("There is no safe connection to the server: {said}"),
        Some(67) => "The server refused the user name or the password".into(),
        _ if said.is_empty() => "The message was not sent".into(),
        _ => format!("The server did not take it: {said}"),
    })
}

fn settings_for(account: &MailAccount, password: &str, to: &[String], file: &Path) -> String {
    let mut out = String::new();
    let mut set = |name: &str, value: &str| {
        let value = value.replace('\\', "\\\\").replace('"', "\\\"");
        let value = value.replace('\n', "\\n").replace('\r', "\\r");
        let _ = writeln!(out, "{name} = \"{value}\"");
    };
    let scheme = match account.security {
        MailSecurity::Tls => "smtps",
        _ => "smtp",
    };
    let (server, port) = (&account.server, account.port);
    set("url", &format!("{scheme}://{server}:{port}/localhost"));
    set("proto", "=smtp,smtps");
    set("mail-from", &format!("<{}>", account.address));
    for address in to {
        set("mail-rcpt", &format!("<{address}>"));
    }
    if !account.user.is_empty() {
        set("user", &format!("{}:{password}", account.user));
    }
    set("upload-file", &file.to_string_lossy());
    set("connect-timeout", "20");
    set("max-time", "300");
    if account.security != MailSecurity::None {
        out.push_str("ssl-reqd\n");
    }
    out.push_str("silent\nshow-error\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_a_cell() {
        let good = |t| mail_addresses(t).unwrap();
        assert_eq!(good("jane@example.org"), ["jane@example.org"]);
        assert_eq!(
            good(" Jane <jane@example.org>; joe.b+x@mail.example.org "),
            ["jane@example.org", "joe.b+x@mail.example.org"]
        );
        assert_eq!(good("").len(), 0);
        for bad in [
            "jane",
            "@x.org",
            "a@b@c",
            "a b@x.org",
            "a@x.org\r\nBcc: b@x.org",
            "a@x.org>",
            "-T@x.org",
            "jäne@x.org",
        ] {
            assert!(mail_addresses(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn headers_hold_any_letters_and_nothing_else() {
        assert_eq!(header_text("Hello"), "Hello");
        assert_eq!(header_text("a\r\nBcc: b"), "a  Bcc: b");
        let long = header_text(&"Grüße aus Köln ".repeat(8));
        let lines: Vec<&str> = long.split("\r\n ").collect();
        assert!(lines.len() > 2);
        let mut text = String::new();
        for line in lines {
            assert!(line.len() <= 75);
            let inner = line.strip_prefix("=?UTF-8?B?").unwrap().strip_suffix("?=");
            let bytes = STANDARD.decode(inner.unwrap()).unwrap();
            text.push_str(&String::from_utf8(bytes).unwrap());
        }
        assert_eq!(text, "Grüße aus Köln ".repeat(8).trim());
    }

    #[test]
    fn pictures_become_parts() {
        let html = r#"<p><img src="data:image/png;base64,AQID" alt="x">, <img src="y.png"></p>"#;
        let (page, parts) = without_pictures(html, "7");
        assert_eq!(
            page,
            r#"<p><img src="cid:picture1.7" alt="x">, <img src="y.png"></p>"#
        );
        assert_eq!(parts.len(), 1);
        assert!(parts[0].contains("Content-ID: <picture1.7>") && parts[0].contains("AQID"));
    }

    #[test]
    fn what_is_typed_stays_within_its_setting() {
        let account = MailAccount {
            address: "a@x.org".into(),
            server: "x.org".into(),
            user: "me".into(),
            ..MailAccount::default()
        };
        let text = settings_for(
            &account,
            "a\"\nurl = \"b\\",
            &["b@x.org".into()],
            Path::new("f"),
        );
        assert!(text.contains(r#"user = "me:a\"\nurl = \"b\\""#), "{text}");
        assert!(text.contains("\nssl-reqd\n"));
        assert!(check_account(&account, "x").is_ok());
        for wrong in ["x.org/evil", "", "x org"] {
            let account = MailAccount {
                server: wrong.into(),
                ..account.clone()
            };
            assert!(check_account(&account, "").is_err());
        }
        let open = MailAccount {
            security: MailSecurity::None,
            ..account
        };
        assert!(check_account(&open, "x").is_err() && check_account(&open, "").is_ok());
    }
}
