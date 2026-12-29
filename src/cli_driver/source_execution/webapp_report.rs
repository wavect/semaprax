//! Read-only selectors cannot also request an application output directory.
use semaprax::webapp::{self, ClientProjection, ProjectionOptions};
use std::path::Path;

pub(super) fn usage() -> u8 {
    eprintln!("usage: semaprax webapp <file> [-o|--output dir] [--title text] [--api]");
    eprintln!(
        "       semaprax webapp <file> (--api [--json] | (--rust-client | --rust-api) [--read-only]) [--entity <path>]..."
    );
    eprintln!("       semaprax webapp <file> --graph");
    eprintln!(
        "       semaprax webapp <file> --rust-client --pin-projection [--title text] [--read-only] [--entity <path>]..."
    );
    2
}

// Consuming a report flag as a directory or title would turn a read into a write.
// Other dash-prefixed strings remain valid application values.
pub(super) fn app_value(arg: Option<&str>) -> Result<&str, u8> {
    match arg {
        None
        | Some(
            "-o" | "--output" | "--title" | "--entity" | "--api" | "--json" | "--rust-client"
            | "--rust-api" | "--read-only" | "--graph" | "--pin-projection",
        ) => Err(usage()),
        Some(value) => Ok(value),
    }
}

pub(super) fn entity(arg: Option<&str>) -> Result<&str, u8> {
    arg.filter(|value| !value.is_empty() && !value.starts_with('-'))
        .ok_or_else(usage)
}

#[derive(Default)]
pub(super) struct Selectors<'a> {
    pub api: bool,
    pub json: bool,
    pub mode: Option<&'a str>,
    pub read_only: bool,
    pub pin: bool,
}

impl Selectors<'_> {
    pub(super) fn is_report(&self) -> bool {
        self.read_only || self.pin || self.json || self.mode.is_some()
    }
}

pub(super) fn options(title: Option<&str>) -> Result<ProjectionOptions, u8> {
    let options = ProjectionOptions::default();
    match title {
        None => Ok(options),
        Some(title) => options
            .with_title(title)
            .map_err(|error| super::report(&[error], false)),
    }
}

pub(super) fn print(
    source: &Path,
    flags: Selectors<'_>,
    output: bool,
    title: Option<&str>,
    entities: &[&str],
) -> Result<(), u8> {
    if output || (!flags.pin && title.is_some()) {
        return Err(usage());
    }
    let project = |format| webapp::project_client(source, format, entities);
    let text = match (flags.api, flags.json, flags.mode, flags.read_only) {
        (false, false, Some("--rust-client"), reader) if flags.pin => {
            webapp::pinned_rust_client(source, entities, reader, &options(title)?)
        }
        _ if flags.pin => return Err(usage()),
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
