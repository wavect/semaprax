//! Read-only selectors cannot also request an application output directory.
use semaprax::webapp::{self, ClientProjection};
use std::path::Path;

pub(super) fn usage() -> u8 {
    eprintln!("usage: semaprax webapp <file> [-o|--output dir] [--title text] [--api]");
    eprintln!(
        "       semaprax webapp <file> (--api [--json] | --rust-client) [--entity <path>]..."
    );
    2
}

pub(super) fn entity(arg: Option<&str>) -> Result<&str, u8> {
    arg.filter(|value| !value.is_empty() && !value.starts_with('-'))
        .ok_or_else(usage)
}

pub(super) fn print(
    source: &Path,
    selectors: (bool, bool, bool),
    app_options: bool,
    entities: &[&str],
) -> Result<(), u8> {
    let format = match selectors {
        (true, false, false) if !app_options => ClientProjection::Api,
        (true, true, false) if !app_options => ClientProjection::ApiJson,
        (false, false, true) if !app_options => ClientProjection::Rust,
        _ => return Err(usage()),
    };
    let text = webapp::project_client(source, format, entities)
        .map_err(|errors| super::report(&errors, false))?;
    print!("{text}");
    Ok(())
}
