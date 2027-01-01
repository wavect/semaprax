//! Webapp starter creation, read-only reports and generation.
use semaprax::webapp::{self, ClientProjection, ProjectionOptions};
use std::path::{Path, PathBuf};

pub(super) fn usage() -> u8 {
    eprintln!("usage: semaprax webapp <file> [-o|--output dir] [--title text] [--api]");
    eprintln!(
        "       semaprax webapp <file> (--api [--json] | (--rust-client | --rust-api) [--read-only] [--sessions]) [--entity <path>]..."
    );
    eprintln!("       semaprax webapp <file> --graph");
    eprintln!(
        "       semaprax webapp <file> --rust-client --pin-projection [--title text] [--read-only] [--sessions] [--entity <path>]..."
    );
    eprintln!("       semaprax webapp <file> --verify-site <dir> [--title text]");
    eprintln!("       semaprax webapp --new <fresh-directory>");
    2
}

// Consuming a report flag as a directory or title would turn a read into a write.
// Other dash-prefixed strings remain valid application values.
pub(super) fn app_value(arg: Option<&str>) -> Result<&str, u8> {
    match arg {
        None
        | Some(
            "-o" | "--output" | "--title" | "--entity" | "--api" | "--json" | "--rust-client"
            | "--rust-api" | "--read-only" | "--graph" | "--pin-projection" | "--new"
            | "--verify-site" | "--sessions",
        ) => Err(usage()),
        Some(value) => Ok(value),
    }
}

pub(super) fn operand(arg: Option<&str>) -> Result<&str, u8> {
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
    pub sessions: bool,
    pub verify: Option<&'a str>,
}

impl Selectors<'_> {
    pub(super) fn is_report(&self) -> bool {
        self.read_only
            || self.sessions
            || self.pin
            || self.json
            || self.mode.is_some()
            || self.verify.is_some()
    }
}

fn options(title: Option<&str>) -> Result<ProjectionOptions, u8> {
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
    if flags.sessions
        && (flags.verify.is_some() || !matches!(flags.mode, Some("--rust-client" | "--rust-api")))
    {
        return Err(usage());
    }
    if let Some(directory) = flags.verify {
        if output
            || flags.api
            || flags.json
            || flags.mode.is_some()
            || flags.pin
            || flags.read_only
            || !entities.is_empty()
        {
            return Err(usage());
        }
        let projection = webapp::generate_with_options(source, &options(title)?)
            .map_err(|errors| super::report(&errors, false))?;
        webapp::verify_site(Path::new(directory), &projection)
            .map_err(|error| super::report(&[error], false))?;
        println!("Verified all {} webapp files.", projection.files.len());
        return Ok(());
    }
    if output || (!flags.pin && title.is_some()) {
        return Err(usage());
    }
    let project = |format| webapp::project_client(source, format, entities);
    let text = match (flags.api, flags.json, flags.mode, flags.read_only) {
        (false, false, Some("--rust-client"), reader) if flags.sessions => {
            let pin = flags.pin.then(|| options(title)).transpose()?;
            webapp::rust_session_client(source, entities, reader, pin.as_ref())
        }
        (false, false, Some("--rust-api"), reader) if flags.sessions && !flags.pin => {
            webapp::rust_session_api(source, entities, reader)
        }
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

// The caller selects an existing, trusted parent. Claim a fresh leaf and
// never delete an uncertain partial result or merge into an older project.
pub(super) fn starter(args: &[String]) -> Result<(), u8> {
    use semaprax::diagnostic::Diagnostic;
    use std::{fs, io::Write};
    let [destination] = args else {
        return Err(usage());
    };
    let root = Path::new(destination);
    if root.file_name().is_none()
        || destination.starts_with('-')
        || destination.chars().any(char::is_control)
    {
        return Err(usage());
    }
    let failure = |error: std::io::Error| {
        let diagnostic = Diagnostic::io("SPX-WA104", format!("cannot create Web starter: {error}"))
            .with_help("use a fresh directory under an existing writable parent; inspect any partial output before retrying");
        super::report(&[diagnostic], false)
    };
    fs::create_dir(root).map_err(failure)?;
    for (name, contents) in [
        (".gitignore", "/site/\n/data/\n/backups/\n"),
        ("README.md", include_str!("webapp-starter.md")),
        (
            "workboard.spx",
            include_str!("../../../examples/webapp/workboard.spx"),
        ),
    ] {
        fs::File::create_new(root.join(name))
            .and_then(|mut file| file.write_all(contents.as_bytes()))
            .map_err(failure)?;
    }
    let app = webapp::generate(&root.join("workboard.spx"))
        .map_err(|errors| super::report(&errors, false))?;
    webapp::write(&root.join("site"), &app).map_err(|error| super::report(&[error], false))?;
    println!("Created Workboard. Open README.md in the new directory for setup and deployment.");
    Ok(())
}

pub(super) fn generate(
    source: &Path,
    output: Option<PathBuf>,
    title: Option<&str>,
    api: bool,
) -> Result<(), u8> {
    let options = options(title)?;
    let projection = webapp::generate_with_options(source, &options)
        .map_err(|errors| super::report(&errors, false))?;
    if api {
        print!("{}", projection.api);
        return Ok(());
    }
    let output = output.unwrap_or_else(|| PathBuf::from("webapp"));
    webapp::write(&output, &projection).map_err(|error| super::report(&[error], false))?;
    println!(
        "webapp {} -> {}: {}\nrun: node {}",
        source.display(),
        output.display(),
        projection.counts.summary(),
        output.join("server.mjs").display()
    );
    Ok(())
}
