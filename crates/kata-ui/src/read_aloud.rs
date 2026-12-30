//! Reads the text to the user with the speech program of the system.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use kata_model::{DocPos, Document, InlineKind, RevisionKind, Selection};
use kata_primitives::NodeId;

use crate::commands::WordCommand;
use crate::controller::{AppController, ViewMode};
use crate::paint::Paint;
use crate::widgets::{UiRect, WidgetAction};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AloudCommand {
    /// Starts at the cursor, or stops.
    Toggle,
    Pause,
    Next,
    Previous,
    Speed(i8),
}

/// A program that speaks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Speech {
    /// speech-dispatcher
    SpdSay(PathBuf),
    Espeak(PathBuf),
    /// macOS
    Say(PathBuf),
    PowerShell(PathBuf),
    /// Says nothing. The next sentence comes when [`AppController::sentence_done`] is called.
    Silent,
}

fn in_path(name: &str) -> Option<PathBuf> {
    let folders = std::env::var_os("PATH")?;
    std::env::split_paths(&folders)
        .map(|f| f.join(name))
        .find(|f| f.is_file())
}

impl Speech {
    pub fn find() -> Option<Self> {
        if cfg!(target_os = "macos") {
            return in_path("say").map(Self::Say);
        }
        if cfg!(windows) {
            return in_path("powershell.exe").map(Self::PowerShell);
        }
        in_path("spd-say").map(Self::SpdSay).or_else(|| {
            let names = ["espeak-ng", "espeak"];
            names.into_iter().find_map(in_path).map(Self::Espeak)
        })
    }

    /// The program and what it is started with. The text itself goes to its input, or comes last
    /// after a mark that ends the options.
    fn command(&self, speed: i8, lang: &str, text: &str) -> Option<(Command, bool)> {
        let speed = i32::from(speed.clamp(-5, 5));
        let new = |path: &Path| Command::new(path);
        Some(match self {
            Self::SpdSay(path) => {
                let mut c = new(path);
                c.arg("--wait").arg("--rate").arg((speed * 18).to_string());
                if !lang.is_empty() {
                    c.arg("--language").arg(lang);
                }
                c.arg("--").arg(text);
                (c, false)
            }
            Self::Espeak(path) => {
                let mut c = new(path);
                c.arg("-s").arg((175 + speed * 25).to_string());
                if !lang.is_empty() {
                    c.arg("-v").arg(lang);
                }
                c.arg("--stdin");
                (c, true)
            }
            Self::Say(path) => {
                let mut c = new(path);
                c.arg("-r").arg((180 + speed * 25).to_string());
                c.arg("-f").arg("-");
                (c, true)
            }
            Self::PowerShell(path) => {
                let mut c = new(path);
                let script = format!(
                    "[Console]::InputEncoding=[Text.Encoding]::UTF8;\
                     Add-Type -AssemblyName System.Speech;\
                     $s=New-Object System.Speech.Synthesis.SpeechSynthesizer;$s.Rate={speed};\
                     $s.Speak([Console]::In.ReadToEnd())"
                );
                c.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
                (c, true)
            }
            Self::Silent => return None,
        })
    }

    fn start(&self, speed: i8, lang: &str, text: &str) -> std::io::Result<Option<Child>> {
        let Some((mut command, by_input)) = self.command(speed, lang, text) else {
            return Ok(None);
        };
        command
            .stdin(if by_input {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = kata_primitives::without_console(&mut command).spawn()?;
        if let Some(mut input) = child.stdin.take() {
            // A program that ended early has its own reason; it is noticed when it is waited for.
            let _ = input.write_all(text.as_bytes());
        }
        Ok(Some(child))
    }
}

/// A sentence of a paragraph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sentence {
    pub para: NodeId,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// What is being read.
#[derive(Debug)]
pub struct Aloud {
    speech: Speech,
    sentences: Vec<Sentence>,
    at: usize,
    paused: bool,
    child: Option<Child>,
    /// How often a sentence ended at once, which means that the program does not work.
    failed: u32,
    started: std::time::Instant,
}

impl Drop for Aloud {
    fn drop(&mut self) {
        self.hush();
    }
}

impl Aloud {
    fn hush(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            // speech-dispatcher speaks in another process.
            if let Speech::SpdSay(path) = &self.speech {
                let stop = Command::new(path)
                    .arg("--stop")
                    .stdin(Stdio::null())
                    .spawn();
                if let Ok(mut stop) = stop {
                    let _ = stop.wait();
                }
            }
        }
    }

    pub fn sentence(&self) -> Option<&Sentence> {
        self.sentences.get(self.at)
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }
}

/// The sentences of a paragraph, without deleted and hidden text.
fn sentences_of(doc: &Document, para: NodeId) -> Vec<Sentence> {
    let Some(p) = doc.paragraph(para) else {
        return Vec::new();
    };
    // Letters with their places in the paragraph
    let mut letters: Vec<(usize, char)> = Vec::new();
    let mut offset = 0;
    for run in &p.runs {
        let gone = run
            .revision
            .as_ref()
            .is_some_and(|r| r.kind == RevisionKind::Delete)
            || run.props.vanish == kata_model::ToggleProp::ToggleOn;
        if !gone {
            match &run.content {
                InlineKind::Text(text) => {
                    letters.extend(text.char_indices().map(|(n, c)| (offset + n, c)));
                }
                InlineKind::Field { cached_result, .. } => {
                    letters.extend(cached_result.chars().map(|c| (offset, c)));
                }
                InlineKind::Tab | InlineKind::SoftBreak | InlineKind::PageBreak => {
                    letters.push((offset, ' '));
                }
                _ => {}
            }
        }
        offset += run.content.logical_len();
    }
    let whole = offset;
    let mut out = Vec::new();
    let mut from = 0;
    let mut n = 0;
    while n < letters.len() {
        let c = letters[n].1;
        n += 1;
        let asian = matches!(c, '。' | '！' | '？');
        if !matches!(c, '.' | '!' | '?' | '…') && !asian {
            continue;
        }
        while n < letters.len()
            && matches!(
                letters[n].1,
                '.' | '!' | '?' | '"' | '\'' | ')' | '”' | '’' | '»'
            )
        {
            n += 1;
        }
        let ends = asian || n == letters.len() || letters[n].1.is_whitespace();
        // "e.g. this", "J. Smith": a small letter goes on, one letter is a name.
        let next = letters[n..]
            .iter()
            .map(|l| l.1)
            .find(|c| !c.is_whitespace());
        let word: Vec<char> = letters[from..n]
            .iter()
            .rev()
            .map(|l| l.1)
            .skip_while(|c| !c.is_alphanumeric())
            .take_while(|c| c.is_alphanumeric())
            .collect();
        let short = c == '.' && word.len() == 1 && word[0].is_alphabetic();
        let goes_on = c == '.' && next.is_some_and(char::is_lowercase);
        if ends && !short && !goes_on {
            out.push((from, n));
            from = n;
        }
    }
    out.push((from, letters.len()));
    let place = |n: usize| letters.get(n).map_or(whole, |l| l.0);
    out.into_iter()
        .filter_map(|(from, to)| {
            let text: String = letters[from..to].iter().map(|l| l.1).collect();
            let blank = text.chars().take_while(|c| c.is_whitespace()).count();
            text.chars().any(char::is_alphanumeric).then(|| Sentence {
                para,
                start: place(from + blank),
                end: place(to),
                text: text.trim().to_string(),
            })
        })
        .collect()
}

impl AppController {
    pub(crate) fn run_aloud_command(&mut self, command: AloudCommand) {
        match command {
            AloudCommand::Toggle => {
                if self.aloud.take().is_none() {
                    self.start_aloud();
                } else {
                    self.status_message = None;
                }
            }
            AloudCommand::Pause => {
                if let Some(aloud) = &mut self.aloud {
                    aloud.paused = !aloud.paused;
                    if aloud.paused {
                        aloud.hush();
                    } else {
                        self.speak();
                    }
                } else {
                    self.start_aloud();
                }
            }
            AloudCommand::Next => self.step_aloud(1),
            AloudCommand::Previous => self.step_aloud(-1),
            AloudCommand::Speed(by) => {
                let speed = &mut self.settings.reading.speed;
                *speed = (*speed + by).clamp(-5, 5);
                let label = match *speed {
                    0 => "Usual speed".to_string(),
                    n => format!("Speed {n:+}"),
                };
                self.save_settings();
                self.say(label);
                if self.aloud.as_ref().is_some_and(|a| !a.paused) {
                    self.speak();
                }
            }
        }
    }

    fn start_aloud(&mut self) {
        let speech = match &self.speech {
            Some(speech) => Some(speech.clone()),
            None if self.may_start_programs => Speech::find(),
            None => None,
        };
        let Some(speech) = speech else {
            self.say(if cfg!(target_os = "linux") {
                "To read aloud, install speech-dispatcher or espeak-ng"
            } else {
                "This system has no program that can read aloud"
            });
            return;
        };
        let selection = self.doc.selection;
        let all = self.doc.ordered_paragraph_ids();
        let place = |pos: DocPos| {
            let para = all.iter().position(|p| *p == pos.paragraph).unwrap_or(0);
            (para, pos.byte_offset)
        };
        // Selected text only, or from the cursor to the end
        let (mut from, mut to) = (place(selection.anchor), place(selection.head));
        if from > to {
            std::mem::swap(&mut from, &mut to);
        }
        let only = !selection.is_collapsed();
        if !only && self.is_reading() {
            // The cursor may be far from what is on the screen.
            from = self.place_in_view().map_or(from, place);
        }
        let mut sentences = Vec::new();
        for (n, para) in all.iter().enumerate().skip(from.0) {
            if only && n > to.0 {
                break;
            }
            let own = sentences_of(&self.doc, *para).into_iter();
            sentences.extend(own.filter(|s| {
                (n > from.0 || s.end > from.1) && (!only || n < to.0 || s.start < to.1)
            }));
        }
        if sentences.is_empty() {
            self.say("There is no text to read from here");
            return;
        }
        self.aloud = Some(Aloud {
            speech,
            sentences,
            at: 0,
            paused: false,
            child: None,
            failed: 0,
            started: std::time::Instant::now(),
        });
        self.speak();
    }

    /// Starts with the sentence that it is at.
    fn speak(&mut self) {
        let speed = self.settings.reading.speed;
        let Some(aloud) = &mut self.aloud else {
            return;
        };
        aloud.hush();
        let Some(sentence) = aloud.sentences.get(aloud.at).cloned() else {
            self.aloud = None;
            self.say("Read to the end");
            return;
        };
        let para = self.doc.paragraph(sentence.para);
        let props = para.map(|p| p.run_props_at(sentence.start + 1));
        let lang = props
            .and_then(|p| self.doc.resolve_run_props(sentence.para, &p))
            .map(|p| p.lang);
        let lang = lang.unwrap_or_default();
        let lang: String = lang.split('-').next().unwrap_or("").to_string();
        aloud.started = std::time::Instant::now();
        match aloud.speech.start(speed, &lang, &sentence.text) {
            Ok(child) => aloud.child = child,
            Err(error) => {
                self.aloud = None;
                self.say(format!("Could not read aloud: {error}"));
                return;
            }
        }
        let pos = DocPos::body(sentence.para, sentence.start);
        let shows = self.layout.caret_rect(pos).is_some_and(|(page, rect)| {
            let canvas = self.active_part().canvas;
            let dpi = self.effective_dpi();
            self.page_rects().get(page).is_some_and(|(_, [x, y, ..])| {
                let (x, y) = (x + rect.x.to_px_f32(dpi), y + rect.y.to_px_f32(dpi));
                canvas.contains(x, y) && y + 60.0 < canvas.y + canvas.h
            })
        });
        if self.view_mode == ViewMode::Immersive && self.settings.reading.lines > 0 {
            self.doc.selection = Selection::caret(pos);
        }
        if !shows {
            self.show_pos(pos);
        }
    }

    fn step_aloud(&mut self, by: isize) {
        if let Some(aloud) = &mut self.aloud {
            aloud.at = aloud.at.saturating_add_signed(by);
            aloud.failed = 0;
            if !aloud.paused {
                self.speak();
            }
        }
    }

    /// The program is through with a sentence.
    pub fn sentence_done(&mut self) {
        if self.aloud.as_ref().is_some_and(|a| !a.paused) {
            self.step_aloud_on();
        }
    }

    fn step_aloud_on(&mut self) {
        if let Some(aloud) = &mut self.aloud {
            aloud.at += 1;
        }
        self.speak();
    }

    /// Goes on with the next sentence once one is read. Returns whether something changed.
    pub fn poll_aloud(&mut self) -> bool {
        let Some(aloud) = &mut self.aloud else {
            return false;
        };
        let Some(child) = &mut aloud.child else {
            return false;
        };
        let done = match child.try_wait() {
            Ok(None) => return false,
            Ok(Some(status)) => status.success(),
            Err(_) => false,
        };
        aloud.child = None;
        if !done {
            aloud.failed += 1;
        }
        if aloud.failed >= 3 {
            self.aloud = None;
            self.say("The speech program does not work on this system");
            return true;
        }
        self.step_aloud_on();
        true
    }

    /// The text of the sentence that is read.
    pub fn sentence_read(&self) -> Option<String> {
        let sentence = self.aloud.as_ref()?.sentence()?;
        Some(sentence.text.clone())
    }

    pub fn reads_aloud(&self) -> bool {
        self.aloud.as_ref().is_some_and(|a| !a.paused)
    }
}

/// Buttons at the top right while something is read.
pub(crate) fn draw_aloud_bar(paint: &mut Paint<'_>, ctrl: &AppController) {
    let Some(aloud) = &ctrl.aloud else {
        return;
    };
    let pal = paint.pal;
    let area = ctrl.page_area();
    let run = |c| WidgetAction::Word(WordCommand::Aloud(c));
    let speed = ctrl.settings.reading.speed;
    let label = if speed == 0 {
        "Speed".to_string()
    } else {
        format!("Speed {speed:+}")
    };
    let items = [
        ("Back", run(AloudCommand::Previous), "Sentence before"),
        (
            if aloud.paused { "Play" } else { "Pause" },
            run(AloudCommand::Pause),
            "Pause or go on",
        ),
        ("Next", run(AloudCommand::Next), "Next sentence"),
        ("Slower", run(AloudCommand::Speed(-1)), "Read more slowly"),
        ("Faster", run(AloudCommand::Speed(1)), "Read faster"),
        ("Stop", run(AloudCommand::Toggle), "Stop reading aloud"),
    ];
    let sizes: Vec<f32> = items
        .iter()
        .map(|i| paint.width(i.0, 11.5, false) + 18.0)
        .collect();
    let extra = paint.width(&label, 10.5, false) + 14.0;
    let wide = sizes.iter().sum::<f32>() + extra + 16.0;
    let bar = UiRect::new(area.x + area.w - wide - 12.0, area.y + 10.0, wide, 34.0);
    paint.fill(
        UiRect::new(bar.x + 1.0, bar.y + 3.0, bar.w, bar.h),
        6.0,
        kata_primitives::Color::rgba(0, 0, 0, 50),
    );
    paint.fill(bar, 6.0, pal.ribbon_card_bg);
    paint.outline(bar, 6.0, 1.0, pal.border);
    paint.hit(bar, WidgetAction::Noop, "");
    let mut x = bar.x + 8.0;
    for ((name, action, tip), w) in items.into_iter().zip(sizes) {
        let r = UiRect::new(x, bar.y + 5.0, w, 24.0);
        if paint.over(r) {
            paint.fill(r, 4.0, pal.hover_bg);
        }
        paint.write((x + 9.0, r.y + 16.0), 11.5, false, pal.text, name);
        paint.hit(r, action, tip);
        x += w;
    }
    paint.write((x + 6.0, bar.y + 21.0), 10.5, false, pal.text_muted, &label);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_end_where_people_stop() {
        let mut doc = Document::new_empty();
        let para = doc.first_paragraph_id();
        let text = "Dr. J. Smith came at 3.30 p.m. and left. \"Why?\" Nobody knew! Yes";
        doc.paragraphs.get_mut(&para).expect("there is one").runs =
            vec![kata_model::Run::text(text, kata_model::RunProps::default())];
        let found = sentences_of(&doc, para);
        let texts: Vec<&str> = found.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Dr.",
                "J. Smith came at 3.30 p.m. and left.",
                "\"Why?\"",
                "Nobody knew!",
                "Yes"
            ]
        );
        for s in &found {
            assert_eq!(&text[s.start..s.end], s.text);
        }
    }
}
