#![deny(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use kata_app::{run_export_pdf, run_inspect_layout, run_validate_docx};
use kata_io::{mail_merge_combined, parse_csv_records, parse_json_records};
use kata_layout::LayoutEngine;
use kata_model::Document;
use kata_ooxml::{read_docx_file, write_docx_file};
use kata_review::compare_documents;
use kata_ui::{AppController, run_desktop_app};

#[derive(Parser)]
#[command(
    name = "kata",
    version = env!("KATA_FULL_VERSION"),
    about = "Kata — Open-source Microsoft Word–compatible word processor in Rust"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Optional `.docx` file to open in desktop GUI mode.
    file: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Commands {
    /// Export a `.docx` file to deterministic vector PDF.
    Export {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Convert between formats, for example a PDF to an editable `.docx`.
    Convert {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// Password of a protected PDF.
        #[arg(long)]
        password: Option<String>,
    },
    /// Dump deterministic `LayoutSnapshot` JSON for debugging or testing.
    InspectLayout {
        input: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Validate a `.docx` file and optionally verify lossless round-trip layout parity.
    Validate {
        input: PathBuf,
        #[arg(long)]
        roundtrip_check: bool,
    },
    /// Compare two `.docx` files and output a Track Changes diff `.docx`.
    Compare {
        original: PathBuf,
        revised: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value = "Reviewer")]
        author: String,
    },
    /// Mail-merge a `.docx`/`.dotx` template with a CSV or JSON data file into a combined `.docx`.
    MailMerge {
        template: PathBuf,
        data: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Download free open-source global fonts (Office Core + Arabic + Chinese + Japanese + Korean + Global Noto).
    DownloadFonts {
        /// Download all catalog fonts (including secondary/regional packs) instead of the default pack.
        #[arg(long)]
        all: bool,
    },
}

fn main() -> ExitCode {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();

    let cli = Cli::parse();
    match cli.command {
        Some(Commands::Export { input, output }) => match run_export_pdf(&input, &output) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("kata export error: {e}");
                ExitCode::FAILURE
            }
        },
        Some(Commands::Convert {
            input,
            output,
            password,
        }) => match kata_app::run_convert(&input, &output, password.as_deref()) {
            Ok(notices) => {
                for notice in notices {
                    eprintln!("note: {notice}");
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("kata convert error: {e}");
                ExitCode::FAILURE
            }
        },
        Some(Commands::InspectLayout { input, output }) => match run_inspect_layout(&input) {
            Ok(json) => {
                if let Some(path) = output {
                    if let Err(e) = std::fs::write(&path, json) {
                        eprintln!("failed to write {}: {e}", path.display());
                        return ExitCode::FAILURE;
                    }
                } else {
                    println!("{json}");
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("kata inspect-layout error: {e}");
                ExitCode::FAILURE
            }
        },
        Some(Commands::Validate {
            input,
            roundtrip_check,
        }) => match run_validate_docx(&input, roundtrip_check) {
            Ok(()) => {
                println!("OK: {}", input.display());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("kata validate error: {e}");
                ExitCode::FAILURE
            }
        },
        Some(Commands::Compare {
            original,
            revised,
            output,
            author,
        }) => {
            let res = (|| -> Result<(), String> {
                let orig = read_docx_file(&original).map_err(|e| e.to_string())?;
                let rev = read_docx_file(&revised).map_err(|e| e.to_string())?;
                let diff = compare_documents(&orig, &rev, &author);
                write_docx_file(&diff, &output).map_err(|e| e.to_string())
            })();
            match res {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("kata compare error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some(Commands::MailMerge {
            template,
            data,
            output,
        }) => {
            let res = (|| -> Result<(), String> {
                let tmpl = read_docx_file(&template).map_err(|e| e.to_string())?;
                let raw = std::fs::read_to_string(&data).map_err(|e| e.to_string())?;
                let records = if data
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                {
                    parse_json_records(&raw).map_err(|e| e.to_string())?
                } else {
                    parse_csv_records(&raw)
                };
                let merged = mail_merge_combined(&tmpl, &records);
                write_docx_file(&merged, &output).map_err(|e| e.to_string())
            })();
            match res {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("kata mail-merge error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some(Commands::DownloadFonts { all }) => {
            let dir = kata_layout::kata_font_cache_dir();
            println!("Downloading open-source fonts into {}...", dir.display());
            let mut ok = 0_usize;
            let mut failed = 0_usize;
            for entry in kata_layout::FONT_CATALOG {
                if !all && !entry.in_default_pack {
                    continue;
                }
                print!("  {} ({}) ... ", entry.family, entry.description);
                match kata_layout::download_catalog_font(entry, &dir) {
                    Ok((p, bytes)) => {
                        println!("OK ({} KB -> {})", bytes.len() / 1024, p.display());
                        ok += 1;
                    }
                    Err(e) => {
                        println!("FAILED: {e}");
                        failed += 1;
                    }
                }
            }
            println!("Done: {ok} installed, {failed} failed.");
            if failed == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        None => {
            let fonts = LayoutEngine::system_with_fallback();
            let mut ctrl = AppController::new(Document::new_empty(), fonts);
            // A protected file asks for its password in the window.
            if let Some(path) = cli.file
                && !ctrl.open_file_path(&path)
                && ctrl.locked_file.is_none()
            {
                eprintln!("{}", ctrl.status_message.unwrap_or_default());
                return ExitCode::FAILURE;
            }
            ctrl.maybe_auto_download_missing_scripts();
            let recovery = kata_app::default_recovery_dir()
                .and_then(|dir| kata_app::attach_recovery(&mut ctrl, &dir));
            let keeper = recovery.map(|r| Box::new(r) as Box<dyn kata_ui::SessionKeeper>);
            match run_desktop_app(ctrl, keeper) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("kata GUI error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}
