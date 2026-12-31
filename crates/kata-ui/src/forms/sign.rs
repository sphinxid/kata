//! Signing a document with a certificate, and the list of its signatures.

use std::path::{Path, PathBuf};

use kata_io::sign::{Identity, KeyError, Signing, metafile, sign_document};
use kata_model::graphic::{SignatureLine, SignedLine};
use kata_model::{DocSignature, Graphic, SignatureState};
use kata_primitives::{RectTwip, Twip};

use super::{FormData, FormKind};
use crate::controller::AppController;
use crate::file_panel::FilePanelMode;
use crate::form::{Form, Input, Key, Sample};

/// How long a certificate that is made here can be used, in years
const YEARS: i32 = 5;

fn short(path: &Path) -> String {
    let name = path.file_stem().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// A moment as people write it
fn moment(time: &str) -> String {
    let read = kata_model::Moment::read(time);
    read.map_or_else(
        || time.to_string(),
        |m| {
            format!(
                "{}/{}/{} {:02}:{:02} UTC",
                m.month, m.day, m.year, m.hour, m.minute
            )
        },
    )
}

/// What there is to say about a signature.
fn about(s: &DocSignature) -> Vec<String> {
    let mut out = vec![match &s.state {
        SignatureState::Valid if s.is_partial => {
            "The signed parts are unchanged, but something was added to the file later.".into()
        }
        SignatureState::Valid => "The document has not been changed since it was signed.".into(),
        SignatureState::Changed => "INVALID: the document was changed after it was signed.".into(),
        SignatureState::Broken(why) => format!("INVALID: {why}."),
    }];
    if !s.text.is_empty() && s.text != s.signer {
        out.push(format!("Signed as: {}", s.text));
    }
    out.push(format!("Certificate of: {}", s.signer));
    out.push(if s.self_made {
        "Nobody else vouches for this certificate. Ask the signer whether it is theirs.".into()
    } else {
        format!(
            "Issued by: {}. Kata does not check whether this issuer can be trusted.",
            s.issuer
        )
    });
    if !s.in_time {
        out.push("The certificate was not valid at that time.".into());
    }
    out.push(format!(
        "When, by the clock of the signer: {}",
        moment(&s.time)
    ));
    if !s.comments.is_empty() {
        out.push(format!("Purpose: {}", s.comments));
    }
    out
}

impl AppController {
    /// The line that is selected, if it can be signed on.
    pub(crate) fn selected_signature_line(&self) -> Option<SignatureLine> {
        match self.selected_graphic() {
            Some(Graphic::Signature(line)) => Some(line.clone()),
            _ => None,
        }
    }

    fn known_certificates(&self) -> Vec<PathBuf> {
        let known = self.settings.certificates.iter();
        known.filter(|p| p.is_file()).cloned().collect()
    }

    /// Signs the document, on the selected line if there is one.
    pub(super) fn sign_form(&mut self) -> Option<Form> {
        let line = self.selected_signature_line();
        if line.as_ref().is_some_and(|l| l.signed.is_some()) {
            return self.signatures_form();
        }
        let mut f = Form::new(FormKind::Sign, "Sign", 520.0);
        f.note(match &line {
            Some(line) if !line.instructions.is_empty() => line.instructions.clone(),
            _ => kata_model::graphic::SIGNING_NOTE.into(),
        });
        f.note("Kata saves the document and signs that file. Whoever opens it can see whether anything was changed since then.");
        if line.is_some() {
            f.text("name", "Type your name:", 12, "");
        }
        if line.as_ref().is_none_or(|l| l.allow_comments) {
            f.text("purpose", "Purpose for signing this document:", 12, "");
        }
        let known = self.known_certificates();
        let names: Vec<String> = known.iter().map(|p| short(p)).collect();
        let first = (!names.is_empty()).then_some(0);
        f.pick("with", "Sign with certificate:", 12, names, first);
        f.button("file", "Open Certificate File...", 6);
        f.button("make", "Create a Certificate...", 6);
        f.secret(
            "password",
            "Password of the certificate file, if it has one:",
            12,
        );
        if line.is_some() {
            f.add("sample", "Preview:", 12, Input::Preview(110.0));
        }
        f.ok = "Sign";
        f.data = FormData::Sign(line.map(Box::new), known);
        Some(f)
    }

    pub(super) fn press_in_sign_form(&mut self, key: Key) {
        match key {
            "file" => self.open_builtin_file_browser(FilePanelMode::Certificate, ""),
            _ => self.open_form(FormKind::NewCertificate),
        }
    }

    /// Takes a file with a certificate to sign with.
    pub(crate) fn use_certificate(&mut self, path: PathBuf) {
        self.settings.certificates.retain(|p| *p != path);
        self.settings.certificates.insert(0, path);
        self.settings.certificates.truncate(10);
        self.save_settings();
        if let Some(mut form) = self.form.take() {
            if form.kind == FormKind::Sign {
                self.sync_certificates(&mut form);
                form.focus_on("password");
            }
            self.form = Some(form);
        }
    }

    /// Shows a certificate that was just made.
    pub(super) fn sync_certificates(&self, form: &mut Form) {
        let known = self.known_certificates();
        form.set_options("with", known.iter().map(|p| short(p)).collect(), Some(0));
        if let FormData::Sign(_, files) = &mut form.data {
            *files = known;
        }
        // Not on the button any more, where a space would press it again
        form.focus_on(if form.part("name").is_some() {
            "name"
        } else {
            "with"
        });
    }

    pub(super) fn new_certificate_form(&self) -> Form {
        let mut f = Form::new(FormKind::NewCertificate, "Create a Certificate", 480.0);
        f.note("This makes a certificate for you on this computer. With it others can see that a document was not changed after you signed it.");
        f.note("Nobody else vouches that it is yours. For contracts you may need one from an authority, which you can open as a .pfx or .p12 file.");
        f.text("name", "Your name:", 12, self.settings.user_name.clone());
        f.text(
            "email",
            "Your e-mail address (optional; others can see it):",
            12,
            "",
        );
        f.ok = "Create";
        f
    }

    pub(super) fn apply_new_certificate(&mut self, f: &Form) -> Result<(), String> {
        let name = f.text_of("name").trim().to_string();
        if name.is_empty() {
            return Err("Type your name".into());
        }
        let folder = self.data_folder("certificates");
        let folder = folder.ok_or("There is no place on this computer to keep a certificate")?;
        let now = chrono::Utc::now();
        // It is good from yesterday on, as clocks differ.
        let start = now - chrono::Duration::days(1);
        let (from, year) = (
            start.format("%Y%m%d%H%M%S").to_string(),
            &start.format("%Y"),
        );
        let year: i32 = year.to_string().parse().unwrap_or(2026);
        let day = match &from[4..8] {
            "0229" => "0228",
            day => day,
        };
        let to = format!("{}{day}{}", year + YEARS, &from[8..]);
        let text = Identity::create(&name, f.text_of("email").trim(), &from, &to)
            .map_err(|e| explain(&e))?;
        crate::versions::private_folder(&folder).map_err(|e| e.to_string())?;
        let plain: String = name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || " -_.".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let plain = plain.trim_matches(['.', ' ']);
        let mut names = (1..).map(|n| match n {
            1 => format!("{plain}.pem"),
            n => format!("{plain} {n}.pem"),
        });
        let path = names.find_map(|n| Some(folder.join(n)).filter(|p| !p.exists()));
        let path = path.ok_or("There is no free name")?;
        write_secret(&path, text.as_bytes()).map_err(|e| e.to_string())?;
        // It is there when the dialog for signing shows again.
        self.settings.certificates.insert(0, path);
        self.settings.certificates.truncate(10);
        self.save_settings();
        Ok(())
    }

    fn typed_line(f: &Form, line: &SignatureLine, time: &str) -> SignatureLine {
        SignatureLine {
            signed: Some(SignedLine {
                text: f.text_of("name").trim().to_string(),
                time: time.into(),
                is_valid: true,
            }),
            ..line.clone()
        }
    }

    pub(super) fn sign_sample(&self, f: &Form, room: (f32, f32)) -> Option<Sample> {
        let FormData::Sign(Some(line), _) = &f.data else {
            return None;
        };
        let line = Self::typed_line(f, line, &crate::commands::review::now());
        let side = |px: f32| Twip((px * 15.0) as i32);
        let (w, h) = (192.0, 96.0);
        let rect = RectTwip::new(side((room.0 - w) / 2.0), side(8.0), side(w), side(h));
        let graphic = Graphic::Signature(line);
        Some(Sample {
            commands: kata_layout::graphic::graphic_commands(
                &graphic,
                &self.doc.theme,
                self.fonts(),
                rect,
            ),
            dpi: 96.0,
        })
    }

    pub(super) fn apply_sign_form(&mut self, f: &Form) -> Result<(), String> {
        let FormData::Sign(line, files) = &f.data else {
            return Err("The document cannot be signed".into());
        };
        let path = self.current_file.clone();
        let path = path.filter(|p| crate::files::extension(p).as_deref() == Some("docx"));
        let path =
            path.ok_or("Save the document as a Word document (.docx) first, then sign it")?;
        let text = f.text_of("name").trim().to_string();
        if line.is_some() && text.is_empty() {
            return Err("Type your name to sign".into());
        }
        let file = f.chosen("with").and_then(|n| files.get(n));
        let file = file.ok_or("Open a certificate file or create a certificate first")?;
        let bytes =
            std::fs::read(file).map_err(|e| format!("The certificate could not be read: {e}"))?;
        let identity = Identity::read(&bytes, f.text_of("password")).map_err(|e| explain(&e))?;
        let time = crate::commands::review::now();
        if !identity.certificate.covers(&time) {
            return Err("This certificate is not valid today".into());
        }
        // Good signatures of others stay, bad ones would only be in the way.
        if self
            .doc
            .signatures()
            .iter()
            .any(|s| s.state != SignatureState::Valid)
        {
            return Err("Remove the invalid signatures first".into());
        }
        let pictures = line.as_ref().map(|line| {
            let good = Self::typed_line(f, line, &time);
            let bad = SignatureLine {
                signed: good.signed.clone().map(|s| SignedLine {
                    is_valid: false,
                    ..s
                }),
                ..good.clone()
            };
            (self.metafile_of(good), self.metafile_of(bad))
        });
        let signing = Signing {
            line: line.as_ref().map(|l| l.id.clone()),
            text,
            comments: f.text_of("purpose").trim().to_string(),
            time,
            pictures,
        };
        let signed = sign_document(&mut self.doc, &identity, &signing);
        signed.map_err(|e| format!("The document could not be signed: {e}"))?;
        self.relayout();
        if !self.save_file_path(&path) {
            self.doc.remove_signatures();
            self.relayout();
            return Err("The signed document could not be saved".into());
        }
        self.say(format!("Signed by {}", identity.certificate.subject));
        Ok(())
    }

    fn metafile_of(&self, line: SignatureLine) -> Vec<u8> {
        let (w, h) = (Twip(3840), Twip(1920));
        let image = self.image_of(&Graphic::Signature(line), (w, h), 144.0);
        metafile(image.width, image.height, &image.pixels, (w.0, h.0))
    }

    /// Everything about the signatures of the document.
    pub(super) fn signatures_form(&mut self) -> Option<Form> {
        let signatures = self.doc.signatures().to_vec();
        if signatures.is_empty() {
            return self.sign_form();
        }
        let mut f = Form::new(FormKind::Signatures, "Signatures", 560.0);
        for s in &signatures {
            f.title(if s.text.is_empty() {
                &s.signer
            } else {
                &s.text
            });
            for line in about(s) {
                f.note(line);
            }
        }
        f.note("A signed document cannot be changed. To change it, its signatures have to go; the signed file on the disk stays as it is until you save.");
        f.button("remove", "Remove Signatures", 6);
        f.button("more", "Sign Too...", 6);
        f.ok = "Close";
        Some(f)
    }

    pub(super) fn press_in_signatures(&mut self, key: Key) {
        self.close_form();
        if key == "remove" {
            self.doc.remove_signatures();
            // The file with the signatures is another one than what would be saved now.
            self.edited();
            self.relayout();
            self.say("The signatures were removed, and the document can be changed");
        } else {
            self.deselect_object();
            self.open_form(FormKind::Sign);
        }
    }

    /// What the bar above a signed document says.
    pub(crate) fn signature_notice(&self) -> Option<&'static str> {
        let signatures = self.doc.signatures();
        if signatures.is_empty() {
            return None;
        }
        Some(
            if signatures.iter().any(|s| s.state != SignatureState::Valid) {
                "This document has invalid signatures."
            } else if signatures.iter().any(|s| s.is_partial) {
                "This document is signed, but parts of the file were added later."
            } else {
                "This document is signed and was not changed since. It is protected against changes."
            },
        )
    }
}

fn explain(error: &KeyError) -> String {
    match error {
        KeyError::Password => "The password of the certificate file is not right".into(),
        KeyError::Other(why) => why.clone(),
    }
}

/// Writes a file that only its owner can read.
fn write_secret(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}
