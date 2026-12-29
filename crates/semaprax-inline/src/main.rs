//! Read-only Rust API inspection for a single inline declaration.
#![forbid(unsafe_code)]

use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let expected = ["preview", "--rust-api"].map(std::ffi::OsString::from);
    if !std::env::args_os().skip(1).eq(expected) {
        eprintln!("usage: semaprax-inline preview --rust-api < source.rs");
        return ExitCode::from(2);
    }
    let report = match semaprax_inline::preview_rust_api(io::stdin().lock()) {
        Ok(bytes) => bytes,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };
    if io::stdout().lock().write_all(&report).is_err() {
        eprintln!("SPX-INLINE003 cannot write SDK preview");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
