//! Read-only selectors cannot also request an application output directory.
use semaprax::webapp;
use std::path::Path;

pub(super) fn print(
    source: &Path,
    selectors: (bool, bool, bool),
    app_options: bool,
) -> Result<(), u8> {
    let result = match selectors {
        (true, true, false) if !app_options => webapp::api_json(source),
        (false, false, true) if !app_options => webapp::rust_client(source),
        _ => {
            eprintln!("use webapp <file> --api --json or webapp <file> --rust-client alone");
            return Err(2);
        }
    };
    let text = result.map_err(|errors| super::report(&errors, false))?;
    print!("{text}");
    Ok(())
}
