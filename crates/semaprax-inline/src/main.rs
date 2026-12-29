//! Local project creation and read-only Rust API inspection.
#![forbid(unsafe_code)]

mod starter;

use std::io;
use std::path::Path;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: semaprax-inline preview --rust-api [--diagnostic-json] < source.rs");
    eprintln!(
        "       semaprax-inline new <fresh-directory> --helper <absolute-path-to-semaprax-inline>"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let Ok(args) = std::env::args_os()
        .skip(1)
        .take(5)
        .map(|arg| arg.into_string())
        .collect::<Result<Vec<_>, _>>()
    else {
        return usage();
    };
    match args.as_slice() {
        [cmd, dest, flag, helper] if cmd == "new" && flag == "--helper" => create(dest, helper),
        [cmd, flag, rest @ ..] if cmd == "preview" && flag == "--rust-api" => match rest {
            [] => preview(false),
            [option] if option == "--diagnostic-json" => preview(true),
            _ => usage(),
        },
        _ => usage(),
    }
}

fn create(dest: &str, helper: &str) -> ExitCode {
    if dest.is_empty()
        || dest.starts_with('-')
        || !Path::new(helper).is_absolute()
        || dest.chars().chain(helper.chars()).any(char::is_control)
    {
        return usage();
    }
    match starter::create(dest, helper) {
        Ok(()) => {
            println!("created inline Rust project");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("SPX-INLINE005 cannot create inline Rust project: {error}");
            ExitCode::FAILURE
        }
    }
}

fn preview(json: bool) -> ExitCode {
    match semaprax_inline::write_rust_api(io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if json {
                eprintln!("{}", error.diagnostic_json());
            } else {
                eprintln!("{error}");
            }
            ExitCode::FAILURE
        }
    }
}
