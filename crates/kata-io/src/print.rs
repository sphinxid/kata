//! Printing through the print system of the computer: CUPS on Linux and macOS, which takes a PDF,
//! and that of Windows, which takes pictures.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::IoError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printer {
    pub name: String,
    pub is_default: bool,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Sides {
    #[default]
    One,
    /// The pages turn like those of a book.
    LongEdge,
    /// The pages turn like those of a notepad.
    ShortEdge,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum PrintPaper {
    /// The paper of the document, in points.
    Document { width: u32, height: u32 },
    /// Pages are made to fit the paper in the printer.
    #[default]
    Printer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintJobOptions {
    /// `None` is the default printer.
    pub printer_name: Option<String>,
    pub title: String,
    pub copies: u16,
    /// Whether every copy comes out complete before the next one starts.
    pub collate: bool,
    pub sides: Sides,
    pub color: bool,
    /// 1, 2, 4, 6, 9 or 16.
    pub pages_per_sheet: u8,
    pub paper: PrintPaper,
    /// Windows writes what the printer would get into this file.
    pub to_file: Option<PathBuf>,
}

/// A page as a picture, with its size in points.
#[derive(Clone, Debug)]
pub struct PrintedPage {
    pub png: Vec<u8>,
    pub width: f32,
    pub height: f32,
}

/// Whether pages have to be pictures, for [`print_pages`], and not a PDF for [`print_pdf`].
pub const PRINTS_PICTURES: bool = cfg!(windows);

/// Columns and rows of the pages on a sheet, and whether the sheet lies when the pages stand.
pub fn arrangement(per_sheet: u8, upright: bool) -> (usize, usize, bool) {
    let (columns, rows, turned) = match per_sheet {
        2 => (2, 1, true),
        4 => (2, 2, false),
        6 => (3, 2, true),
        9 => (3, 3, false),
        16 => (4, 4, false),
        _ => (1, 1, false),
    };
    if upright {
        (columns, rows, turned)
    } else {
        (rows, columns, turned)
    }
}

impl Default for PrintJobOptions {
    fn default() -> Self {
        Self {
            printer_name: None,
            title: "Document".into(),
            copies: 1,
            collate: true,
            sides: Sides::One,
            color: true,
            pages_per_sheet: 1,
            paper: PrintPaper::Printer,
            to_file: None,
        }
    }
}

/// The name CUPS has for a paper size given in points, upright or not.
fn paper_name(width: u32, height: u32) -> String {
    const SIZES: [(&str, u32, u32); 9] = [
        ("Letter", 612, 792),
        ("Legal", 612, 1008),
        ("Tabloid", 792, 1224),
        ("Executive", 522, 756),
        ("A3", 842, 1191),
        ("A4", 595, 842),
        ("A5", 420, 595),
        ("A6", 297, 420),
        ("ISOB5", 499, 709),
    ];
    let (narrow, long) = (width.min(height), width.max(height));
    let same = |w: u32, h: u32| narrow.abs_diff(w) <= 3 && long.abs_diff(h) <= 3;
    match SIZES.iter().find(|(_, w, h)| same(*w, *h)) {
        Some((name, ..)) => (*name).to_string(),
        None => format!("Custom.{narrow}x{long}"),
    }
}

/// What `lp` is started with.
fn lp_arguments(options: &PrintJobOptions) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(name) = &options.printer_name {
        args.extend(["-d".to_string(), name.clone()]);
    }
    args.extend(["-t".to_string(), options.title.clone()]);
    args.extend(["-n".to_string(), options.copies.max(1).to_string()]);
    let mut set = |option: String| args.extend(["-o".to_string(), option]);
    if options.copies > 1 {
        set(format!("collate={}", options.collate));
    }
    let sides = match options.sides {
        Sides::One => "one-sided",
        Sides::LongEdge => "two-sided-long-edge",
        Sides::ShortEdge => "two-sided-short-edge",
    };
    set(format!("sides={sides}"));
    if !options.color {
        set("print-color-mode=monochrome".into());
    }
    if options.pages_per_sheet > 1 {
        set(format!("number-up={}", options.pages_per_sheet));
    }
    match options.paper {
        PrintPaper::Document { width, height } => {
            set(format!("media={}", paper_name(width, height)));
        }
        PrintPaper::Printer => set("fit-to-page".into()),
    }
    args
}

/// Finds a program of the print system. Some systems install them as `cups.lp` and so on.
fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<PathBuf> = std::env::split_paths(&path).collect();
    folders.extend(["/usr/bin", "/usr/local/bin", "/snap/bin"].map(PathBuf::from));
    [name.to_string(), format!("cups.{name}")]
        .iter()
        .flat_map(|name| folders.iter().map(move |dir| dir.join(name)))
        .find(|file| file.is_file())
}

fn command(name: &str) -> Result<Command, IoError> {
    let missing = || IoError::Print("this computer has no print system that Kata can use".into());
    let mut command = Command::new(find_program(name).ok_or_else(missing)?);
    // The answers are read by a program.
    command.env("LC_ALL", "C").stdin(Stdio::null());
    Ok(command)
}

/// Prints pages that are made as pictures one after the other.
pub fn print_pages(
    count: usize,
    page: &mut dyn FnMut(usize) -> Result<PrintedPage, IoError>,
    options: &PrintJobOptions,
) -> Result<(), IoError> {
    crate::print_windows::print_pages(count, page, options)
}

/// Lists the printers, the default one marked. Asks the network, so it can take a while.
pub fn list_printers() -> Result<Vec<Printer>, IoError> {
    if cfg!(windows) {
        return crate::print_windows::list_printers();
    }
    let ask = |arguments: &[&str]| -> Result<String, IoError> {
        let output = command("lpstat")?.args(arguments).output()?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let mut names = ask(&["-e"])?;
    if names.trim().is_empty() {
        // Older versions only know the printers that were set up.
        let accepting = ask(&["-a"])?;
        let first = accepting
            .lines()
            .filter_map(|l| l.split_whitespace().next());
        names = first.collect::<Vec<_>>().join("\n");
    }
    let default = ask(&["-d"])?;
    let default = default.rsplit_once(": ").map(|(_, name)| name.trim());
    let mut printers: Vec<Printer> = Vec::new();
    for name in names.lines().map(str::trim).filter(|n| !n.is_empty()) {
        if printers.iter().all(|p| p.name != name) {
            printers.push(Printer {
                name: name.to_string(),
                is_default: default == Some(name),
            });
        }
    }
    Ok(printers)
}

/// Hands a PDF over to the print system.
pub fn print_pdf(pdf: &[u8], options: &PrintJobOptions) -> Result<(), IoError> {
    let mut child = command("lp")?
        .args(lp_arguments(options))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // `lp` may not be allowed to read files of other programs, but it always reads its input.
    let written = child.stdin.take().map(|mut input| input.write_all(pdf));
    let output = child.wait_with_output()?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr);
        let reason = text.trim().trim_start_matches("lp:").trim();
        return Err(IoError::Print(if reason.is_empty() {
            "the print system refused the document".into()
        } else {
            reason.to_string()
        }));
    }
    written.transpose()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_reaches_the_print_system() {
        let options = PrintJobOptions {
            printer_name: Some("Office".into()),
            title: "-Letter 1".into(),
            copies: 3,
            collate: false,
            sides: Sides::ShortEdge,
            color: false,
            pages_per_sheet: 4,
            paper: PrintPaper::Document {
                width: 842,
                height: 595,
            },
            to_file: None,
        };
        assert_eq!(
            lp_arguments(&options).join(" "),
            "-d Office -t -Letter 1 -n 3 -o collate=false -o sides=two-sided-short-edge \
             -o print-color-mode=monochrome -o number-up=4 -o media=A4"
        );
        assert_eq!(
            lp_arguments(&PrintJobOptions::default()).join(" "),
            "-t Document -n 1 -o sides=one-sided -o fit-to-page"
        );
        assert_eq!(paper_name(612, 792), "Letter");
        assert_eq!(paper_name(300, 200), "Custom.200x300");
    }
}
