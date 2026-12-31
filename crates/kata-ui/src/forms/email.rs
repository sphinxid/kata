//! Mail merge to e-mail messages, the mail account, and contacts from Outlook.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use kata_io::{MailAccount, MailBody, MailSecurity, mail_addresses, mail_message};
use kata_model::AddressPart;

use super::{FormData, FormKind};
use crate::controller::AppController;
use crate::form::{Form, Key, Unit};

const SECURITIES: [(MailSecurity, &str, u16); 3] = [
    (MailSecurity::StartTls, "STARTTLS (mostly port 587)", 587),
    (MailSecurity::Tls, "TLS (mostly port 465)", 465),
    (MailSecurity::None, "None (own network only)", 25),
];

/// Messages that are being sent in the background.
#[derive(Debug)]
pub(crate) struct Sending {
    total: usize,
    done: usize,
    /// What was not sent, and why
    failed: Vec<String>,
    news: Receiver<(String, Result<(), String>)>,
    stop: Arc<AtomicBool>,
}

/// A message that waits to be sent: the addresses and the bytes.
type Waiting = (Vec<String>, Vec<u8>);

impl AppController {
    // ------------------------------------------------------------------------------- contacts

    pub(super) fn contacts_form() -> Form {
        let mut f = Form::new(FormKind::Contacts, "Choose from Outlook Contacts", 520.0);
        f.note("Kata reads the file into which Outlook writes your contacts. It does not look into Outlook itself.");
        f.title("Outlook for Windows (classic)");
        f.note("File > Open & Export > Import/Export > Export to a file > Comma Separated Values, then choose the folder Contacts.");
        f.title("New Outlook and Outlook on the web");
        f.note("People > Manage contacts > Export contacts.");
        f.note("Contact cards (.vcf) and the files that Google Contacts and Thunderbird write work too.");
        f.ok = "Open the File...";
        f
    }

    // -------------------------------------------------------------------------------- account

    fn sender(&self) -> String {
        let account = &self.settings.mail_account;
        if account.address.is_empty() || account.server.is_empty() {
            return "Not set up yet".into();
        }
        format!("{} through {}", account.address, account.server)
    }

    pub(super) fn account_form(&self) -> Form {
        let account = &self.settings.mail_account;
        let mut f = Form::new(FormKind::MailAccount, "Mail Account", 480.0);
        let name = if account.name.is_empty() {
            &self.settings.user_name
        } else {
            &account.name
        };
        f.text("name", "Your name:", 12, name.clone());
        f.text(
            "address",
            "Your e-mail address:",
            12,
            account.address.clone(),
        );
        f.text(
            "server",
            "Server for outgoing mail (SMTP):",
            8,
            account.server.clone(),
        );
        f.text("port", "Port:", 4, account.port.to_string());
        let names = SECURITIES.map(|s| s.1);
        let at = SECURITIES.iter().position(|s| s.0 == account.security);
        f.pick("security", "Encryption:", 12, names, at);
        f.text(
            "user",
            "User name (often the e-mail address):",
            12,
            account.user.clone(),
        );
        f.secret("password", "Password:", 12);
        f.set_text("password", self.mail.password.clone());
        f.note("The password is only kept until you close Kata. Many providers ask for a password made for one app.");
        f
    }

    pub(super) fn account_changed(f: &mut Form, key: Key) {
        if key == "security"
            && let Some((_, _, port)) = f.chosen("security").and_then(|n| SECURITIES.get(n))
        {
            // Only a usual port is changed, not one that was typed.
            let now = f.text_of("port").trim().parse::<u16>();
            if now.is_err() || SECURITIES.iter().any(|s| Ok(s.2) == now) {
                f.set_text("port", port.to_string());
            }
        }
    }

    pub(super) fn apply_account(&mut self, f: &Form) -> Result<(), String> {
        let text = |key| f.text_of(key).trim().to_string();
        let account = MailAccount {
            name: text("name"),
            address: text("address"),
            server: text("server"),
            port: text("port").parse().map_err(|_| "The port is a number")?,
            security: f
                .chosen("security")
                .and_then(|n| SECURITIES.get(n))
                .map_or(MailSecurity::StartTls, |s| s.0),
            user: text("user"),
        };
        let password = f.text_of("password").to_string();
        kata_io::check_account(&account, &password)?;
        self.settings.mail_account = account;
        self.mail.password = password;
        self.save_settings();
        Ok(())
    }

    pub(super) fn sync_sender(&self, f: &mut Form) {
        f.set_text("sender", self.sender());
        // It may have been about the account.
        f.error = None;
    }

    // ------------------------------------------------------------------------------- messages

    pub(super) fn email_form(&self) -> Form {
        let how = self.merge_settings();
        let mut f = Form::new(FormKind::MergeEmail, "Merge to E-mail", 520.0);
        let columns = self.merge_columns();
        let known = columns.iter().position(|c| *c == how.mail_column);
        let own = || self.mail.list.matched(&how.matches);
        let to = known.or_else(|| own().get(&AddressPart::Email).copied());
        f.title("Message");
        f.pick(
            "column",
            "To (the column with the addresses):",
            6,
            columns,
            to,
        );
        let bodies = ["HTML", "Plain text", "Attachment (Word document)"];
        let body = if how.mail_attached { 2 } else { 0 };
        f.pick("body", "Mail format:", 6, bodies, Some(body));
        f.text("subject", "Subject line:", 12, how.mail_subject.clone());
        f.title("Recipients");
        self.add_records(&mut f);
        f.title("Send");
        let ways = [
            "Through my mail account",
            "As files for my mail program (.eml)",
        ];
        f.pick("way", "Send:", 12, ways, Some(0));
        f.text("sender", "Mail account:", 8, self.sender());
        f.button("account", "Mail Account...", 4);
        f.enable("sender", false);
        f.ok = "Send";
        f
    }

    pub(super) fn email_changed(f: &mut Form, key: Key) {
        Self::finish_changed(f, key);
        let sends = f.chosen("way") == Some(0);
        f.enable("account", sends);
        f.ok = if sends { "Send" } else { "Make Files" };
    }

    pub(super) fn apply_email(&mut self, f: &Form) -> Result<(), String> {
        if self.mail.sending.is_some() {
            return Err("Other messages are still being sent".into());
        }
        self.load_recipients()?;
        let subject = f.text_of("subject").trim().to_string();
        if subject.is_empty() {
            return Err("Type a subject line".into());
        }
        let column = f
            .chosen("column")
            .ok_or("Choose the column with the addresses")?;
        let sends = f.chosen("way") == Some(0);
        let account = self.settings.mail_account.clone();
        if sends {
            if account.server.is_empty() {
                return Err("Set up the mail account first".into());
            }
            kata_io::check_account(&account, &self.mail.password)?;
            if !account.user.is_empty() && self.mail.password.is_empty() {
                return Err("Type the password of the mail account: click Mail Account...".into());
            }
            if !self.may_start_programs {
                return Err("Kata may not start the program that sends mail here".into());
            }
        }
        let body = match f.chosen("body") {
            Some(1) => MailBody::Text,
            Some(2) => MailBody::Attachment,
            _ => MailBody::Html,
        };
        let which = self.chosen_records(f)?;
        let answers = self.answers_in(f);
        let (how, rows) = (self.merge_settings(), self.recipients());
        let rows = rows.get(which).unwrap_or_default().to_vec();
        let list = &self.mail.list;
        let copies = kata_review::merge_apart(&self.doc, list, &how, rows, &answers);
        if copies.is_empty() {
            return Err("Nobody on the list gets a message".into());
        }

        let name = self.document_name();
        let stem = name.rsplit_once('.').map_or(name.as_str(), |n| n.0);
        let attached = format!("{stem}.docx");
        let date = chrono::Local::now().to_rfc2822();
        let mut failed = Vec::new();
        let mut messages: Vec<Waiting> = Vec::new();
        for (row, doc) in &copies {
            let cell = list.rows.get(*row).and_then(|r| r.get(column));
            let cell = cell.map_or("", String::as_str);
            let to = match mail_addresses(cell) {
                Ok(to) if !to.is_empty() => to,
                Ok(_) => {
                    failed.push(format!("Record {}: there is no address", row + 1));
                    continue;
                }
                Err(e) => {
                    failed.push(format!("Record {}: {e}", row + 1));
                    continue;
                }
            };
            let body = (body, attached.as_str());
            let message = mail_message(&account, &to, &subject, doc, body, &date, !sends);
            messages.push((to, message.map_err(|e| e.to_string())?));
        }
        if messages.is_empty() {
            return Err("Nobody has an address in that column".into());
        }
        let column = list.columns.get(column).cloned().unwrap_or_default();
        if self.doc.settings.merge.is_some() {
            self.edit_merge("Merge to E-mail", |how| {
                how.mail_column = column;
                how.mail_subject = subject;
                how.mail_attached = body == MailBody::Attachment;
            });
        }
        if sends {
            self.start_sending(messages, failed, account);
            return Ok(());
        }
        let folder = self.write_messages(stem, &messages)?;
        self.say(format!(
            "{} message(s) are in {}. Open them with your mail program to send them",
            messages.len(),
            folder.display()
        ));
        if !failed.is_empty() {
            self.mail.report = failed;
            self.open_form(FormKind::MailReport);
        }
        Ok(())
    }

    /// Writes messages next to the document, each to a file.
    fn write_messages(&self, stem: &str, messages: &[Waiting]) -> Result<PathBuf, String> {
        let place = self.current_file.as_ref().and_then(|f| f.parent());
        let place = place
            .map(PathBuf::from)
            .or_else(|| self.data_folder("messages"));
        let place = place.ok_or("Save the document first; the messages go next to it")?;
        let names = (1..1_000).map(|n| match n {
            1 => format!("{stem} - messages"),
            n => format!("{stem} - messages {n}"),
        });
        let folder = names.map(|n| place.join(n)).find(|p| !p.exists());
        let folder = folder.ok_or("There are too many folders with messages")?;
        let failed = |e: std::io::Error| format!("The messages could not be written: {e}");
        crate::versions::private_folder(&folder).map_err(failed)?;
        for (n, (to, message)) in messages.iter().enumerate() {
            let to = to.first().map_or("", String::as_str);
            let safe = |c: char| c.is_ascii_alphanumeric() || "@.-_+".contains(c);
            let to: String = to.chars().filter(|c| safe(*c)).take(80).collect();
            let path = folder.join(format!("{:04} {to}.eml", n + 1));
            std::fs::write(path, message).map_err(failed)?;
        }
        Ok(folder)
    }

    fn start_sending(&mut self, messages: Vec<Waiting>, failed: Vec<String>, by: MailAccount) {
        let (report, news) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, password) = (stop.clone(), self.mail.password.clone());
        self.say(format!("Sending {} message(s)...", messages.len()));
        self.mail.sending = Some(Sending {
            total: messages.len(),
            done: 0,
            failed,
            news,
            stop,
        });
        std::thread::spawn(move || {
            for (to, message) in messages {
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                let result = kata_io::send_mail(&by, &password, &to, &message);
                if report.send((to.join(", "), result)).is_err() {
                    break;
                }
            }
        });
    }

    pub(crate) fn is_sending(&self) -> bool {
        self.mail.sending.is_some()
    }

    pub(crate) fn stop_sending(&mut self) {
        if let Some(sending) = &self.mail.sending {
            sending.stop.store(true, Ordering::Relaxed);
            self.say("Stopping after the message that is on its way");
        }
    }

    /// Takes in what became of the messages. Returns `true` if something changed.
    pub(crate) fn poll_mail(&mut self) -> bool {
        let Some(sending) = &mut self.mail.sending else {
            return false;
        };
        let mut changed = false;
        let ended = loop {
            match sending.news.try_recv() {
                Ok((to, result)) => {
                    changed = true;
                    sending.done += 1;
                    if let Err(e) = result {
                        sending.failed.push(format!("{to}: {e}"));
                    }
                }
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        if !ended {
            if changed {
                let text = format!("Sent {} of {} message(s)...", sending.done, sending.total);
                self.say(text);
            }
            return changed;
        }
        let Some(ended) = self.mail.sending.take() else {
            return changed;
        };
        let mut failed = ended.failed;
        let left = ended.total - ended.done;
        if left > 0 {
            failed.push(format!(
                "{left} message(s) were not sent, as you stopped it"
            ));
        }
        if failed.is_empty() {
            self.say(format!("Sent all {} message(s)", ended.done));
        } else {
            self.say("Not all messages were sent");
            self.mail.report = failed;
            self.open_form(FormKind::MailReport);
        }
        true
    }

    /// Lists the messages that were not sent.
    pub(super) fn mail_report_form(&self) -> Form {
        let mut f = Form::new(FormKind::MailReport, "Messages Not Sent", 560.0);
        f.note("All others are on their way. These need your attention:");
        let report = self.mail.report.clone();
        let rows = report.len().clamp(3, 14);
        f.list("problems", "", 12, rows, report, None);
        f.ok = "Close";
        f.data = FormData::None;
        f
    }

    /// Which of the records to use: all, the current one, or a range.
    pub(super) fn add_records(&self, f: &mut Form) {
        let last = self.recipients().len().max(1) as f64;
        let which = [
            format!("All ({last})"),
            "Current record".to_string(),
            "From ... to ...".to_string(),
        ];
        f.pick("which", "Merge records:", 6, which, Some(0));
        let range = (1.0, last);
        for (key, label, v) in [("from", "From:", 1.0), ("to", "To:", last)] {
            f.number(key, label, 3, Unit::Count, Some(v), 1.0, range);
        }
        let questions = kata_review::merge_questions(&self.doc);
        for (question, key) in questions.iter().zip(super::mailings::ANSWERS) {
            f.text(key, &question.prompt, 12, question.usual.clone());
        }
    }

    pub(super) fn chosen_records(&self, f: &Form) -> Result<std::ops::Range<usize>, String> {
        let count = self.recipients().len();
        Ok(match f.chosen("which") {
            Some(1) => self.mail.at..(self.mail.at + 1).min(count),
            Some(2) => {
                let whole = |key| f.number_of(key).map_or(1, |v| v.round().max(1.0) as usize);
                let (from, to) = (whole("from"), whole("to"));
                if from > to {
                    return Err("The first record comes after the last one".into());
                }
                (from - 1).min(count)..to.min(count)
            }
            _ => 0..count,
        })
    }

    pub(super) fn answers_in(&self, f: &Form) -> std::collections::BTreeMap<String, String> {
        kata_review::merge_questions(&self.doc)
            .into_iter()
            .zip(super::mailings::ANSWERS)
            .map(|(q, key)| (q.prompt, f.text_of(key).to_string()))
            .collect()
    }
}
