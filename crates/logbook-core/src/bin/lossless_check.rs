//! Runs the lossless check on an ADIF file without touching any log.
//!
//!   cargo run --release -p logbook-core --bin lossless-check -- path/to/file.adi
//!
//! The file is only read. Everything else happens in memory.

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let Some(path) = std::env::args_os().nth(1) else {
        eprintln!("Usage: lossless-check <file.adi>");
        return ExitCode::from(2);
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("Can't read {}: {e}", path.to_string_lossy());
            return ExitCode::from(2);
        }
    };
    println!("Checking {}\n", path.to_string_lossy());
    match logbook_core::lossless::check(&bytes).await {
        Ok(r) => {
            print!("{}", r.to_text());
            if r.passed() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("The check could not run: {e}");
            ExitCode::from(2)
        }
    }
}
