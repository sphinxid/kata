//! Printing on Windows, through the .NET part of Windows that `PowerShell` can use. It gets the
//! pages as pictures, because Windows has no program that prints a PDF.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::IoError;
use crate::print::{PrintJobOptions, PrintPaper, PrintedPage, Printer, Sides, arrangement};

const PRINT: &str = include_str!("print_windows.ps1");
/// The default printer comes with a star.
const LIST: &str = "\
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding $false
Add-Type -AssemblyName System.Drawing
$default = (New-Object Drawing.Printing.PrinterSettings).PrinterName
foreach ($name in [Drawing.Printing.PrinterSettings]::InstalledPrinters) {
    if ($name -eq $default) { '*' + $name } else { '-' + $name }
}";

/// A page on a sheet. The size only gives the proportions.
#[derive(Debug, Serialize)]
struct Place {
    file: PathBuf,
    width: f32,
    height: f32,
    column: usize,
    row: usize,
}

#[derive(Debug, Serialize)]
struct Sheet {
    landscape: bool,
    columns: usize,
    rows: usize,
    pages: Vec<Place>,
}

/// In hundredths of an inch, upright.
#[derive(Debug, Serialize)]
struct Paper {
    width: u32,
    height: u32,
}

/// What `print_windows.ps1` reads.
#[derive(Debug, Serialize)]
struct Job {
    title: String,
    printer: Option<String>,
    copies: u16,
    collate: bool,
    duplex: &'static str,
    color: bool,
    paper: Option<Paper>,
    /// Uses all of the paper and not only the part that the printer reaches.
    whole: bool,
    file: Option<PathBuf>,
    sheets: Vec<Sheet>,
}

fn job(options: &PrintJobOptions, pages: Vec<(PathBuf, f32, f32)>) -> Job {
    let per_sheet = usize::from(options.pages_per_sheet.max(1));
    let mut sheets: Vec<Sheet> = Vec::new();
    for (n, (file, width, height)) in pages.into_iter().enumerate() {
        if n % per_sheet == 0 {
            let upright = height >= width;
            let (columns, rows, turned) = arrangement(options.pages_per_sheet, upright);
            sheets.push(Sheet {
                landscape: upright == turned,
                columns,
                rows,
                pages: Vec::new(),
            });
        }
        if let Some(sheet) = sheets.last_mut() {
            sheet.pages.push(Place {
                file,
                width,
                height,
                column: n % per_sheet % sheet.columns,
                row: n % per_sheet / sheet.columns,
            });
        }
    }
    let paper = match options.paper {
        PrintPaper::Printer => None,
        PrintPaper::Document { width, height } => {
            let hundredths = |points: u32| (points * 100 + 36) / 72;
            Some(Paper {
                width: hundredths(width.min(height)),
                height: hundredths(width.max(height)),
            })
        }
    };
    Job {
        title: options.title.clone(),
        printer: options.printer_name.clone(),
        copies: options.copies.max(1),
        collate: options.collate,
        duplex: match options.sides {
            Sides::One => "Simplex",
            Sides::LongEdge => "Vertical",
            Sides::ShortEdge => "Horizontal",
        },
        color: options.color,
        whole: paper.is_some() && per_sheet == 1,
        paper,
        file: options.to_file.clone(),
        sheets,
    }
}

/// `PowerShell` with a script. The part of its answer that says what went wrong is the error.
fn run(script: &str, job: Option<&Path>) -> Result<String, IoError> {
    let root = std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), PathBuf::from);
    let own = root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut command = Command::new(if own.is_file() {
        own
    } else {
        PathBuf::from("powershell.exe")
    });
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::null());
    if let Some(job) = job {
        command.env("KATA_PRINT_JOB", job);
    }
    let output = kata_primitives::without_console(&mut command).output()?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let problem = String::from_utf8_lossy(&output.stderr);
    let problem = problem.trim();
    Err(IoError::Print(if problem.is_empty() {
        "the print system of Windows refused the document".into()
    } else {
        problem.to_string()
    }))
}

fn read_list(text: &str) -> Vec<Printer> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim_end();
            let is_default = line.starts_with('*');
            let name = line.strip_prefix(['*', '-'])?;
            (!name.is_empty()).then(|| Printer {
                name: name.to_string(),
                is_default,
            })
        })
        .collect()
}

pub(crate) fn list_printers() -> Result<Vec<Printer>, IoError> {
    Ok(read_list(&run(LIST, None)?))
}

/// Prints pages that are made one after the other, to not need the memory for all of them.
pub(crate) fn print_pages(
    count: usize,
    page: &mut dyn FnMut(usize) -> Result<PrintedPage, IoError>,
    options: &PrintJobOptions,
) -> Result<(), IoError> {
    let folder = Folder::new()?;
    let mut pages = Vec::with_capacity(count);
    for n in 0..count {
        let made = page(n)?;
        let file = folder.0.join(format!("{n}.png"));
        std::fs::write(&file, &made.png)?;
        pages.push((file, made.width, made.height));
    }
    let description = folder.0.join("job.json");
    let job = serde_json::to_vec(&job(options, pages)).map_err(std::io::Error::from)?;
    std::fs::write(&description, job)?;
    run(PRINT, Some(&description)).map(|_| ())
}

/// A folder for the pages that goes away again.
struct Folder(PathBuf);

impl Folder {
    fn new() -> std::io::Result<Self> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let name = format!("kata-print-{}-{stamp}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(count: usize, width: f32, height: f32) -> Vec<(PathBuf, f32, f32)> {
        let name = |n: usize| PathBuf::from(format!("{n}.png"));
        (0..count).map(|n| (name(n), width, height)).collect()
    }

    #[test]
    fn pages_get_their_place_on_the_sheets() {
        let options = |pages_per_sheet| PrintJobOptions {
            pages_per_sheet,
            ..PrintJobOptions::default()
        };
        let one = job(&options(1), pages(3, 595.0, 842.0));
        assert_eq!(one.sheets.len(), 3);
        assert!(!one.sheets[0].landscape && !one.whole);
        let lying = job(&options(1), pages(1, 842.0, 595.0));
        assert!(lying.sheets[0].landscape);

        let two = job(&options(2), pages(3, 595.0, 842.0));
        assert_eq!(two.sheets.len(), 2);
        assert!(two.sheets[0].landscape, "two upright pages side by side");
        let at: Vec<_> = two.sheets[0]
            .pages
            .iter()
            .map(|p| (p.column, p.row))
            .collect();
        assert_eq!(at, [(0, 0), (1, 0)]);

        let six = job(&options(6), pages(6, 595.0, 842.0));
        let last = six.sheets[0].pages.last().unwrap();
        assert_eq!(
            (last.column + 1, last.row + 1),
            (six.sheets[0].columns, six.sheets[0].rows)
        );
    }

    #[test]
    fn settings_have_the_words_of_windows() {
        let options = PrintJobOptions {
            sides: Sides::ShortEdge,
            copies: 0,
            paper: PrintPaper::Document {
                width: 842,
                height: 595,
            },
            ..PrintJobOptions::default()
        };
        let made = job(&options, pages(1, 842.0, 595.0));
        assert_eq!(
            (made.duplex, made.copies, made.whole),
            ("Horizontal", 1, true)
        );
        let paper = made.paper.unwrap();
        // A4 as Windows has it
        assert!(paper.width.abs_diff(827) <= 1 && paper.height.abs_diff(1169) <= 1);

        let list = read_list("-Office\r\n*Microsoft Print to PDF\r\n\r\n");
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].name, "Microsoft Print to PDF");
        assert!(list[1].is_default && !list[0].is_default);
        // The script is an argument, where such quotes would need care.
        assert!(!PRINT.contains('"') && !LIST.contains('"'));
    }

    /// Prints to a file with the printer that every Windows has. No paper is used.
    #[cfg(windows)]
    #[test]
    fn windows_prints_to_a_file() {
        const PDF: &str = "Microsoft Print to PDF";
        let printers = list_printers().unwrap();
        if printers.iter().all(|p| p.name != PDF) {
            eprintln!("skipped: there is no printer {PDF} in {printers:?}");
            return;
        }
        let folder = Folder::new().unwrap();
        let file = folder.0.join("printed.pdf");
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(400, 566, image::Rgb([200, 30, 30]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let png = png.into_inner();
        let options = PrintJobOptions {
            printer_name: Some(PDF.into()),
            title: "Kata Test Page".into(),
            paper: PrintPaper::Document {
                width: 595,
                height: 842,
            },
            to_file: Some(file.clone()),
            ..PrintJobOptions::default()
        };
        let mut page = |_| {
            Ok(PrintedPage {
                png: png.clone(),
                width: 595.0,
                height: 842.0,
            })
        };
        print_pages(2, &mut page, &options).unwrap();
        // The print system writes the file after the job was handed over.
        let mut found = None;
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let bytes = std::fs::read(&file).unwrap_or_default();
            if let Ok(pdf) = lopdf::Document::load_mem(&bytes) {
                found = Some(pdf.get_pages().len());
                break;
            }
        }
        assert_eq!(found, Some(2));

        let wrong = PrintJobOptions {
            printer_name: Some("No Such Printer".into()),
            ..options
        };
        assert!(print_pages(1, &mut page, &wrong).is_err());
    }
}
