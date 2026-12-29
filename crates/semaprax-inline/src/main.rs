//! Read-only Rust API inspection for a single inline declaration.
#![forbid(unsafe_code)]

use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let valid = args.next().is_some_and(|arg| arg == "preview")
        && args.next().is_some_and(|arg| arg == "--rust-api");
    let option = args.next();
    if !valid
        || option
            .as_ref()
            .is_some_and(|arg| arg != "--diagnostic-json")
        || args.next().is_some()
    {
        eprintln!("usage: semaprax-inline preview --rust-api [--diagnostic-json] < source.rs");
        return ExitCode::from(2);
    }
    match semaprax_inline::write_rust_api(io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if option.is_some() {
                eprintln!("{}", error.diagnostic_json());
            } else {
                eprintln!("{error}");
            }
            ExitCode::FAILURE
        }
    }
}
