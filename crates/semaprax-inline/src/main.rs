//! Local project creation and read-only Rust API inspection.
#![forbid(unsafe_code)]

mod starter;

use starter::Example;
use std::io;
use std::path::Path;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!(
        "usage: semaprax-inline preview (--rust-api | --bindings | --source) [--diagnostic-json] < source.rs"
    );
    eprintln!(
        "       semaprax-inline new <fresh-directory> --helper <absolute-path-to-semaprax-inline> [--callbacks | --library]"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let Ok(args) = std::env::args_os()
        .skip(1)
        // Read one past the longest accepted invocation to reject trailing arguments.
        .take(6)
        .map(|arg| arg.into_string())
        .collect::<Result<Vec<_>, _>>()
    else {
        return usage();
    };
    match args.as_slice() {
        [cmd, dest, flag, helper, rest @ ..] if cmd == "new" && flag == "--helper" => {
            let example = match rest {
                [] => Example::Pure,
                [option] if option == "--callbacks" => Example::Callbacks,
                [option] if option == "--library" => Example::Library,
                _ => return usage(),
            };
            create(dest, helper, example)
        }
        [cmd, flag, rest @ ..] if cmd == "preview" => {
            let json = match rest {
                [] => false,
                [option] if option == "--diagnostic-json" => true,
                _ => return usage(),
            };
            let result = match flag.as_str() {
                "--rust-api" => {
                    semaprax_inline::write_rust_api(io::stdin().lock(), io::stdout().lock())
                }
                "--source" => {
                    semaprax_inline::write_source(io::stdin().lock(), io::stdout().lock())
                }
                "--bindings" => {
                    semaprax_inline::write_bindings(io::stdin().lock(), io::stdout().lock())
                }
                _ => return usage(),
            };
            preview_status(result, json)
        }
        _ => usage(),
    }
}

fn create(dest: &str, helper: &str, example: Example) -> ExitCode {
    if dest.is_empty()
        || dest.starts_with('-')
        || !Path::new(helper).is_absolute()
        || dest.chars().chain(helper.chars()).any(char::is_control)
    {
        return usage();
    }
    match starter::create(dest, helper, example) {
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

fn preview_status(result: Result<(), semaprax_inline::PreviewError>, json: bool) -> ExitCode {
    match result {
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
