#![forbid(unsafe_code)]

use std::io::{self, BufReader};
use std::process::ExitCode;

use kata_mcp::McpServer;

fn main() -> ExitCode {
    if std::env::args()
        .nth(1)
        .is_some_and(|a| a == "--version" || a == "-V")
    {
        println!("kata-mcp {}", env!("KATA_FULL_VERSION"));
        return ExitCode::SUCCESS;
    }
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut server = McpServer::new();
    match server.serve_streams(BufReader::new(stdin.lock()), stdout.lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("kata-mcp I/O error: {e}");
            ExitCode::FAILURE
        }
    }
}
