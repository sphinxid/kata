//! Files of other programs in a document: putting them in, opening them and taking them out
//! again. Lines to sign on are here as well.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use kata_layout::graphic::graphic_commands;
use kata_layout::{DrawCommand, PageDisplayList};
use kata_model::graphic::{Blob, EmbeddedObject, SignatureLine};
use kata_model::{DocOp, Graphic, InlineKind};
use kata_primitives::{Color, NodeId, RectTwip, Twip};

use crate::controller::AppController;
use crate::file_panel::FilePanelMode;
use crate::forms::FormKind;
use crate::object_geometry::ObjectRef;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ObjectCommand {
    FromFile,
    /// What a double click does.
    Open,
    /// In its own program, after a question.
    OpenElsewhere,
    SaveAs,
    /// Shows a symbol instead of what is in it, or the other way.
    Icon,
}

/// A file that was given to another program, and how it was then.
#[derive(Clone, Debug)]
pub(crate) struct Lent {
    path: PathBuf,
    changed: Option<SystemTime>,
    data: Blob,
}

/// Files that other programs only show. Nothing that can run is among them.
const HARMLESS: [&str; 24] = [
    "xlsx", "xls", "ods", "csv", "docx", "doc", "odt", "rtf", "pptx", "ppt", "odp", "pdf", "txt",
    "md", "png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "wav", "mp3", "mp4",
];

/// The largest file that is put into a document.
const LARGEST: u64 = 64 << 20;

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

/// A name that is safe in a folder of Kata.
fn plain_name(object: &EmbeddedObject) -> String {
    let name: String = object
        .file_name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " .-_()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() {
        "Object.bin".into()
    } else {
        name.into()
    }
}

impl AppController {
    pub fn selected_embedded(&self) -> Option<&EmbeddedObject> {
        self.selected_graphic()?.object()
    }

    /// What a graphic looks like as the bytes of a picture, for programs that do not draw it.
    fn picture_of(&self, graphic: &Graphic, (w, h): (Twip, Twip)) -> Option<Vec<u8>> {
        let rect = RectTwip::new(Twip::ZERO, Twip::ZERO, w, h);
        let page = PageDisplayList {
            page_index: 0,
            width: w,
            height: h,
            commands: graphic_commands(graphic, &self.doc.theme, self.fonts(), rect),
        };
        let mut renderer = kata_render::CpuPageRenderer::new();
        let image = renderer.render_page_to_rgba(&page, self.fonts(), 288.0);
        kata_render::png_bytes(&image).ok()
    }

    /// The same without a background. It comes from one picture on white and one on black.
    pub(crate) fn clear_picture_of(
        &self,
        graphic: &Graphic,
        (w, h): (Twip, Twip),
    ) -> Option<Vec<u8>> {
        let rect = RectTwip::new(Twip::ZERO, Twip::ZERO, w, h);
        let own = graphic_commands(graphic, &self.doc.theme, self.fonts(), rect);
        let mut renderer = kata_render::CpuPageRenderer::new();
        // Large pictures need not be as fine.
        let long = f64::from(w.0.max(h.0)) / 1_440.0;
        let dpi = (1_600.0 / long.max(0.1)).clamp(96.0, 288.0) as f32;
        let [on_white, on_black] = [Color::WHITE, Color::BLACK].map(|color| {
            let mut commands = vec![DrawCommand::FillRect { rect, color }];
            commands.extend(own.iter().cloned());
            let page = PageDisplayList {
                page_index: 0,
                width: w,
                height: h,
                commands,
            };
            renderer.render_page_to_rgba(&page, self.fonts(), dpi)
        });
        let mut out = on_white.clone();
        let white = on_white.pixels.as_chunks::<4>().0;
        let black = on_black.pixels.as_chunks::<4>().0;
        let pixels = out.pixels.as_chunks_mut::<4>().0;
        for ((out, white), black) in pixels.iter_mut().zip(white).zip(black) {
            let alpha = 255 - white[0].saturating_sub(black[0]);
            for n in 0..3 {
                let own = u32::from(black[n]) * 255;
                out[n] = own.checked_div(u32::from(alpha)).unwrap_or(0).min(255) as u8;
            }
            out[3] = alpha;
        }
        kata_render::png_bytes(&out).ok()
    }

    /// Inserts an embedded file or a signature line with a picture of it.
    pub(crate) fn insert_old_graphic(
        &mut self,
        label: &str,
        mut graphic: Graphic,
        size: (f64, f64),
    ) {
        if let Graphic::Object(object) = &mut graphic {
            object.has_picture = true;
        }
        let twip = |points: f64| Twip((points * 20.0).round() as i32);
        let picture = self.picture_of(&graphic, (twip(size.0), twip(size.1)));
        let media = picture.map(|bytes| (self.unused_media_id("png"), bytes));
        self.insert_graphic_with(label, graphic, (size.0 / 72.0, size.1 / 72.0), media);
    }

    /// Changes the selected file or line, and the picture of it. `size` is in points.
    pub(crate) fn change_old_graphic(
        &mut self,
        label: &str,
        mut graphic: Graphic,
        size: Option<(f64, f64)>,
    ) {
        let Some(state) = self.selected_object().and_then(|o| self.object_state(o)) else {
            return;
        };
        if let Graphic::Object(object) = &mut graphic {
            object.has_picture = true;
        }
        let twip = |points: f64| Twip((points * 20.0).round() as i32);
        let mut new = state;
        if let Some((w, h)) = size {
            (new.width, new.height) = (twip(w), twip(h));
            new = new.scaled(self.fit_factor(&new));
        }
        let Some(bytes) = self.picture_of(&graphic, (new.width, new.height)) else {
            self.say("This object cannot be drawn");
            return;
        };
        let media_id = self.unused_media_id("png");
        let ops = vec![DocOp::AddMedia {
            media_id: media_id.clone(),
            bytes,
        }];
        self.edit_picture(label, ops, Some(new), |p| {
            p.media_id = media_id;
            p.format.graphic = Some(Box::new(graphic));
        });
    }

    pub(crate) fn insert_embedded(&mut self, object: EmbeddedObject) {
        let size = object.natural_size();
        self.insert_old_graphic("Insert Object", Graphic::Object(object), size);
    }

    /// Puts a file into the document.
    pub(crate) fn embed_path(&mut self, path: &Path) {
        let error = |c: &mut Self, text: String| {
            if let Some(browser) = &mut c.file_browser {
                browser.error_msg = Some(text);
            } else {
                c.say(text);
            }
        };
        let size = std::fs::metadata(path).map_or(0, |m| m.len());
        if size > LARGEST {
            error(
                self,
                "Files of more than 64 MB cannot be put into a document".into(),
            );
            return;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        match std::fs::read(path) {
            Ok(bytes) => {
                self.file_browser = None;
                self.insert_embedded(kata_io::embed_file(&name, bytes));
            }
            Err(e) => error(self, format!("Could not read {name}: {e}")),
        }
    }

    pub(crate) fn run_object_command(&mut self, command: ObjectCommand) {
        if command == ObjectCommand::FromFile {
            self.open_builtin_file_browser(FilePanelMode::InsertObject, "");
            return;
        }
        let Some(object) = self.selected_embedded().cloned() else {
            self.say("Select an embedded object first");
            return;
        };
        match command {
            ObjectCommand::FromFile => {}
            ObjectCommand::Open if object.is_sheet() && Self::is_plain_sheet(&object) => {
                self.open_form(FormKind::SheetObject);
            }
            ObjectCommand::Open | ObjectCommand::OpenElsewhere => {
                if HARMLESS.contains(&object.extension().as_str()) {
                    self.open_form(FormKind::OpenObject);
                } else {
                    self.say(format!(
                        "Kata does not start files of this kind. Save \u{201c}{}\u{201d} with Save Object As",
                        object.file_name
                    ));
                }
            }
            ObjectCommand::SaveAs => {
                let name = plain_name(&object);
                self.open_builtin_file_browser(FilePanelMode::SaveObject, &name);
            }
            ObjectCommand::Icon => {
                if object.cells.is_empty() {
                    self.say("This kind of object is always shown as an icon");
                    return;
                }
                let object = EmbeddedObject {
                    as_icon: !object.as_icon,
                    ..object
                };
                let size = object.natural_size();
                let label = "Display as Icon";
                self.change_old_graphic(label, Graphic::Object(object), Some(size));
            }
        }
    }

    /// Whether a workbook has nothing but values, so that Kata can change it without losing
    /// anything.
    pub(crate) fn is_plain_sheet(object: &EmbeddedObject) -> bool {
        kata_io::embed_sheet(&object.file_name, &object.cells)
            .is_some_and(|new| new.data == object.data)
    }

    pub(crate) fn save_embedded(&mut self, path: &Path) -> bool {
        let Some(object) = self.selected_embedded().cloned() else {
            return false;
        };
        match kata_io::write_whole_file(path, object.data.bytes()) {
            Ok(()) => {
                self.say(format!("Saved {}", path.display()));
                true
            }
            Err(e) => {
                if let Some(browser) = &mut self.file_browser {
                    browser.error_msg = Some(format!("Could not save the object: {e}"));
                }
                false
            }
        }
    }

    /// Opens the selected object in the program that is meant for it.
    pub(crate) fn lend_object(&mut self) -> Result<(), String> {
        let Some(object) = self.selected_embedded().cloned() else {
            return Ok(());
        };
        let folder = std::env::temp_dir().join(format!(
            "kata-objects-{}-{}",
            std::process::id(),
            self.lent.len() + 1
        ));
        crate::versions::private_folder(&folder)
            .and_then(|()| {
                let path = folder.join(plain_name(&object));
                std::fs::write(&path, object.data.bytes())?;
                Ok(path)
            })
            .map(|path| {
                self.lent.push(Lent {
                    changed: modified(&path),
                    data: object.data.clone(),
                    path: path.clone(),
                });
                self.start_program_for(&path);
            })
            .map_err(|e| format!("The file could not be prepared: {e}"))
    }

    fn start_program_for(&mut self, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !self.may_start_programs {
            self.say(format!("Object: {}", path.display()));
            return;
        }
        let started = std::process::Command::new(crate::commands::contents::system_opener())
            .arg(path)
            .spawn();
        self.say(match started {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
                format!("Opened {name}. What you save there is taken over")
            }
            Err(e) => format!("Could not open {name}: {e}"),
        });
    }

    /// Takes over what another program saved. Says whether there was something.
    pub fn take_back_objects(&mut self) -> bool {
        let mut any = false;
        for n in 0..self.lent.len() {
            let now = modified(&self.lent[n].path);
            if now.is_none() || now == self.lent[n].changed || self.form.is_some() {
                continue;
            }
            let Ok(bytes) = std::fs::read(&self.lent[n].path) else {
                continue;
            };
            self.lent[n].changed = now;
            let new = Blob::new(bytes);
            let old = std::mem::replace(&mut self.lent[n].data, new.clone());
            if new == old || new.bytes().is_empty() {
                continue;
            }
            let Some(object) = self.find_embedded(&old) else {
                continue;
            };
            let kept = (self.doc.selection, self.selected_float, self.active_tab);
            self.select_object(object);
            if let Some(object) = self.selected_embedded().cloned() {
                let read = kata_io::embed_file(&object.file_name, new.bytes().to_vec());
                let object = EmbeddedObject {
                    program: object.program,
                    as_icon: object.as_icon || read.cells.is_empty(),
                    ..read
                };
                self.change_old_graphic("Update Object", Graphic::Object(object), None);
                any = true;
            }
            (self.doc.selection, self.selected_float, self.active_tab) = kept;
        }
        any
    }

    fn find_embedded(&self, data: &Blob) -> Option<ObjectRef> {
        let is = |g: Option<&Graphic>| g.and_then(Graphic::object).is_some_and(|o| o.data == *data);
        let float = self.doc.floats.values().find(|f| is(f.graphic()));
        if let Some(float) = float {
            return Some(ObjectRef::Float(float.id));
        }
        self.doc.paragraphs.iter().find_map(|(para, p)| {
            let mut offset = 0;
            for run in &p.runs {
                if let InlineKind::InlineImage { format, .. } = &run.content
                    && is(format.graphic.as_deref())
                {
                    let para: NodeId = *para;
                    return Some(ObjectRef::Inline { para, offset });
                }
                offset += run.content.logical_len();
            }
            None
        })
    }

    pub(crate) fn insert_signature(&mut self, line: SignatureLine) {
        self.insert_old_graphic("Signature Line", Graphic::Signature(line), (192.0, 96.0));
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        if let Some(folder) = self.path.parent() {
            let _ = std::fs::remove_dir(folder);
        }
    }
}
