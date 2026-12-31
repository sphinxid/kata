//! The dialogs for embedded files and lines to sign on.

use kata_layout::graphic::graphic_commands;
use kata_model::Graphic;
use kata_model::graphic::SignatureLine;
use kata_primitives::{RectTwip, Twip};

use super::{FormData, FormKind};
use crate::controller::AppController;
use crate::form::{Form, Input, Sample};

impl AppController {
    /// The question before a file from a document goes to another program.
    pub(super) fn open_object_form(&mut self) -> Option<Form> {
        let object = self.selected_embedded()?;
        let mut f = Form::new(FormKind::OpenObject, "Open Object", 460.0);
        f.note(format!(
            "\u{201c}{}\u{201d} opens in the program your system uses for such files.",
            object.file_name
        ));
        f.note("Only open files from people you trust. What you save there comes back into this document.");
        Some(f)
    }

    /// Asks who is to sign. Changes the selected line if there is one.
    pub(super) fn signature_form(&mut self) -> Form {
        let old = match self.selected_graphic() {
            Some(Graphic::Signature(line)) => Some(line.clone()),
            _ => None,
        };
        let line = old.clone().unwrap_or_default();
        let mut f = Form::new(FormKind::Signature, "Signature Setup", 480.0);
        f.text(
            "signer",
            "Suggested signer (for example, Jane Doe):",
            12,
            &line.signer,
        );
        f.text(
            "title",
            "Suggested signer's title (for example, Manager):",
            12,
            &line.title,
        );
        f.text(
            "email",
            "Suggested signer's e-mail address:",
            12,
            &line.email,
        );
        f.lines(
            "note",
            "Instructions to the signer:",
            12,
            3,
            &line.instructions,
        );
        f.check(
            "comments",
            "Allow the signer to add comments in the Sign dialog",
            12,
            Some(line.allow_comments),
        );
        f.check(
            "date",
            "Show sign date in signature line",
            12,
            Some(line.show_date),
        );
        f.add("sample", "Preview:", 12, Input::Preview(110.0));
        if old.is_some() {
            f.data = FormData::Signature(Box::new(line));
        }
        f
    }

    fn typed_signature(f: &Form) -> SignatureLine {
        let old = match &f.data {
            FormData::Signature(line) => line.as_ref().clone(),
            _ => SignatureLine::default(),
        };
        let text = |key| f.text_of(key).trim().to_string();
        SignatureLine {
            signer: text("signer"),
            title: text("title"),
            email: text("email"),
            instructions: text("note"),
            allow_comments: f.is_on("comments"),
            show_date: f.is_on("date"),
            ..old
        }
    }

    pub(super) fn apply_signature(&mut self, f: &Form) {
        let mut line = Self::typed_signature(f);
        if matches!(f.data, FormData::Signature(_)) {
            self.change_old_graphic("Signature Setup", Graphic::Signature(line), None);
        } else {
            line.id = new_id();
            self.insert_signature(line);
        }
    }

    pub(super) fn signature_sample(&self, f: &Form, room: (f32, f32)) -> Sample {
        let side = |px: f32| Twip((px * 15.0) as i32);
        let (w, h) = (192.0, 96.0);
        let rect = RectTwip::new(side((room.0 - w) / 2.0), side(8.0), side(w), side(h));
        let graphic = Graphic::Signature(Self::typed_signature(f));
        Sample {
            commands: graphic_commands(&graphic, &self.doc.theme, self.fonts(), rect),
            dpi: 96.0,
        }
    }
}

/// Something that no other signature line has.
fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let part = || RandomState::new().build_hasher().finish();
    let (a, b) = (part(), part());
    format!(
        "{{{:08X}-{:04X}-4{:03X}-8{:03X}-{:012X}}}",
        a >> 32,
        a >> 16 & 0xFFFF,
        a & 0xFFF,
        b >> 48 & 0xFFF,
        b & 0xFFFF_FFFF_FFFF
    )
}
