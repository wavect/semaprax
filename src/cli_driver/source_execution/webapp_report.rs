//! Read-only selectors cannot also request an application output directory.
use semaprax::webapp::{self, ClientProjection};
use std::path::Path;

pub(super) fn usage() -> u8 {
    eprintln!("usage: semaprax webapp <file> [-o|--output dir] [--title text] [--api]");
    eprintln!(
        "       semaprax webapp <file> (--api [--json] | (--rust-client | --rust-api) [--read-only]) [--entity <path>]..."
    );
    eprintln!("       semaprax webapp <file> --graph");
    2
}

// Consuming a report flag as a directory or title would turn a read into a write.
// Other dash-prefixed strings remain valid application values.
pub(super) fn app_value(arg: Option<&str>) -> Result<&str, u8> {
    match arg {
        None
        | Some(
            "-o" | "--output" | "--title" | "--entity" | "--api" | "--json" | "--rust-client"
            | "--rust-api" | "--read-only" | "--graph",
        ) => Err(usage()),
        Some(value) => Ok(value),
    }
}

pub(super) fn entity(arg: Option<&str>) -> Result<&str, u8> {
    arg.filter(|value| !value.is_empty() && !value.starts_with('-'))
        .ok_or_else(usage)
}

pub(super) fn print(
    source: &Path,
    selectors: (bool, bool, Option<&str>, bool),
    app_options: bool,
    entities: &[&str],
) -> Result<(), u8> {
    if app_options {
        return Err(usage());
    }
    let project = |format| webapp::project_client(source, format, entities);
    let text = match selectors {
        (false, false, Some("--graph"), false) if entities.is_empty() => webapp::graph_json(source),
        (true, false, None, false) => project(ClientProjection::Api),
        (true, true, None, false) => project(ClientProjection::ApiJson),
        (false, false, Some("--rust-client"), false) => project(ClientProjection::Rust),
        (false, false, Some("--rust-api"), false) => webapp::rust_api(source, entities),
        (false, false, Some("--rust-client"), true) => webapp::rust_reader(source, entities),
        (false, false, Some("--rust-api"), true) => webapp::rust_reader_api(source, entities),
        _ => return Err(usage()),
    }
    .map_err(|errors| super::report(&errors, false))?;
    print!("{text}");
    Ok(())
}
