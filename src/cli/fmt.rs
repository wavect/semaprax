//! The `fmt` invocation grammar and its run.
//!
//! `semaprax fmt <file>|<dir>|semaprax.toml [--check]` formats source files.
//! `semaprax fmt --explicit <file.spx> [--check]` keeps the full Project spelling.
//! `semaprax fmt --manifest <semaprax.toml> [--check]` canonicalizes a valid
//! table manifest's layout without changing its meaning.
//! `semaprax fmt --readable <input>` breaks the long lines of the canonical
//! text for people (`readable`); `semaprax fmt <input>` joins them again.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use semaprax::diagnostic::Diagnostic;
use semaprax::project::ProjectManifest;
use semaprax::ProjectRecords;

use super::manifest_hint::MISSING_MANIFEST_HELP;
use super::project::{is_project_manifest, resolve_positional};

mod preview;
mod readable;
pub(crate) mod staged_write;
use semaprax::diagnostic::terminal_field;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Output {
    Human,
    Json,
    Edits,
    Batch,
    /// The readable text on stdout, and the same as one JSON document.
    Print,
    PrintJson,
}

impl Output {
    pub(crate) fn json(self) -> bool {
        !matches!(self, Self::Human | Self::Print)
    }
}

pub(crate) fn invocation(args: &[String]) -> Result<(FmtOptions, Output), u8> {
    if let [flag, rest @ ..] = args {
        if flag == "--readable" {
            return readable::invocation(rest);
        }
    }
    let output = match args.last().map(String::as_str) {
        Some("--json") => Output::Json,
        Some("--edits") => Output::Edits,
        Some("--batch") => Output::Batch,
        _ => return Ok((parse(args)?, Output::Human)),
    };
    let (option, args) = args.split_last().unwrap();
    if !args.iter().any(|s| s == "--check") {
        eprintln!("fmt {option} requires --check");
        return Err(2);
    }
    let options = parse(args)?;
    if output == Output::Batch && !matches!(options.input, FmtInput::Project(_)) {
        eprintln!("fmt --batch requires a Project directory or semaprax.toml");
        return Err(2);
    }
    Ok((options, output))
}

fn human_path(path: &Path) -> String {
    terminal_field(&path.to_string_lossy()).to_string()
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum FmtInput {
    Source(PathBuf),
    Compact(PathBuf),
    Explicit(PathBuf),
    Project(PathBuf),
    Manifest(PathBuf),
    /// A source or a Project, in the layout for people.
    Readable(Box<FmtInput>),
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct FmtOptions {
    pub(crate) input: FmtInput,
    pub(crate) check: bool,
}

pub(crate) fn parse(args: &[String]) -> Result<FmtOptions, u8> {
    if let [flag, path, tail @ ..] = args {
        if flag == "--compact" || flag == "--explicit" {
            let file = PathBuf::from(path);
            let check = matches!(tail, [opt] if opt == "--check");
            if path.starts_with('-')
                || file.extension().is_none_or(|ext| ext != "spx")
                || (!tail.is_empty() && !check)
            {
                eprintln!("fmt {flag} requires <file.spx> [--check]");
                return Err(2);
            }
            return Ok(FmtOptions {
                input: if flag == "--explicit" {
                    FmtInput::Explicit(file)
                } else {
                    FmtInput::Compact(file)
                },
                check,
            });
        }
    }
    let (path, check, manifest_only) = match args {
        [option, path] if option == "--manifest" && !path.starts_with('-') => (path, false, true),
        [option, path, check]
            if option == "--manifest" && !path.starts_with('-') && check == "--check" =>
        {
            (path, true, true)
        }
        [check, option, path]
            if check == "--check" && option == "--manifest" && !path.starts_with('-') =>
        {
            (path, true, true)
        }
        [path] if !path.starts_with('-') => (path, false, false),
        [path, option] if !path.starts_with('-') && option == "--check" => (path, true, false),
        [option, path] if option == "--check" && !path.starts_with('-') => (path, true, false),
        [option] if option == "--check" => {
            eprintln!("fmt --check requires <file>|<dir>|semaprax.toml");
            return Err(2);
        }
        [option, ..] if option.starts_with('-') => {
            eprintln!("unknown fmt option `{}`", terminal_field(option));
            return Err(2);
        }
        _ => {
            eprintln!("fmt requires exactly <file>|<dir>|semaprax.toml [--check]");
            return Err(2);
        }
    };
    if manifest_only {
        let path = PathBuf::from(path);
        if !is_project_manifest(&path) {
            eprintln!("fmt --manifest requires a path named semaprax.toml");
            return Err(2);
        }
        return Ok(FmtOptions {
            input: FmtInput::Manifest(super::project::normalize_project_path(path)),
            check,
        });
    }
    let input = match resolve_positional(PathBuf::from(path)) {
        path if is_project_manifest(&path) => FmtInput::Project(path),
        path => FmtInput::Source(path),
    };
    Ok(FmtOptions { input, check })
}

/// One source file with its canonical, comment-preserving projection.
struct Formatted {
    path: PathBuf,
    source: String,
    canonical: String,
}

pub(crate) fn editor_preview(source: &str, canonical: &str) -> serde_json::Value {
    preview::buffer(source, canonical)
}

/// The one byte range that differs from the canonical text, and its new text.
pub(crate) fn editor_edit<'a>(source: &str, canonical: &'a str) -> (usize, usize, &'a str) {
    preview::trim(source, canonical)
}

/// The readable layout of a canonical text, as `fmt --readable` writes it.
pub(crate) fn readable_layout(canonical: &str) -> Option<String> {
    readable::layout(canonical)
}

/// The sources of the Project whose `semaprax.toml`, the nearest above `path`,
/// lists it as a source. A manifest that cannot be read as one counts and names
/// none: the explicit text is admitted everywhere, the short text only outside
/// a Project (`SPX-G170`).
fn project_of(path: &Path) -> Option<Vec<PathBuf>> {
    let absolute = std::path::absolute(path).ok()?;
    let manifest = |root: &Path| root.join(super::project::DEFAULT_MANIFEST);
    let root = absolute
        .ancestors()
        .skip(1)
        .find(|root| manifest(root).is_file())?;
    let project = std::fs::read_to_string(manifest(root))
        .ok()
        .and_then(|text| ProjectManifest::parse(&text).ok());
    let Some(project) = project else {
        return Some(Vec::new());
    };
    let sources: Vec<PathBuf> = project.sources().iter().map(|one| root.join(one)).collect();
    sources.contains(&absolute).then_some(sources)
}

/// The records that these sources declare. A source that cannot be read has
/// none here; the run that formats it reports it.
fn records(sources: &[PathBuf]) -> ProjectRecords {
    let texts: Vec<String> = sources
        .iter()
        .filter(|path| reject_symlink_components(path).is_ok())
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .collect();
    ProjectRecords::of(texts.iter().map(String::as_str))
}

/// The default text for the file at `path`: what its
/// Project admits, or the short text of a file that belongs to none.
pub(crate) fn formatted_at(source: &str, path: &Path) -> Result<String, Diagnostic> {
    format_file(source, path, false)
}

fn format_file(source: &str, path: &Path, explicit: bool) -> Result<String, Diagnostic> {
    match project_of(path) {
        Some(sources) => semaprax::formatted_among(source, path, &records(&sources)),
        None if explicit => semaprax::formatted_in_project(source, path),
        None => semaprax::formatted(source, path),
    }
}

/// Format or check every selected file. Diagnostics are reported through
/// `report`, which returns the exit status for a failed run.
pub(crate) fn run(
    options: FmtOptions,
    output: Output,
    report: impl Fn(&[Diagnostic]) -> u8,
) -> Result<(), u8> {
    let FmtOptions { input, check } = options;
    let (input, for_people) = match input {
        FmtInput::Readable(input) => (*input, true),
        input => (input, false),
    };
    let compact = matches!(input, FmtInput::Compact(_));
    let explicit = matches!(input, FmtInput::Explicit(_));
    let root = match &input {
        FmtInput::Project(manifest) => manifest.parent().map(Path::to_path_buf),
        _ => None,
    };
    let (paths, manifest) = match input {
        FmtInput::Readable(_) => return Err(2),
        FmtInput::Source(path) | FmtInput::Compact(path) | FmtInput::Explicit(path) => {
            (vec![path], None)
        }
        FmtInput::Project(manifest_path) => {
            let (paths, bytes) = project_sources(&manifest_path, &report)?;
            (paths, Some(bytes))
        }
        FmtInput::Manifest(manifest_path) => {
            return format_manifest(&manifest_path, check, output, &report);
        }
    };
    let among = manifest.as_ref().map(|_| records(&paths));
    let mut formatted = Vec::with_capacity(paths.len());
    // The canonical texts that the readable ones were made from.
    let mut originals = Vec::new();
    for path in paths {
        reject_symlink_components(&path).map_err(|diagnostic| report(&[diagnostic]))?;
        let read = if compact {
            std::fs::File::open(&path).and_then(|file| {
                let mut source = String::new();
                file.take((1 << 20) + 1).read_to_string(&mut source)?;
                if source.len() > 1 << 20 {
                    return Err(std::io::Error::other("compact source exceeds 1 MiB"));
                }
                Ok(source)
            })
        } else {
            std::fs::read_to_string(&path)
        };
        let source = read.map_err(|error| {
            report(&[Diagnostic::io(
                "SPX-I001",
                format!("cannot read {}: {error}", path.display()),
            )
            .at_path(path.display().to_string())])
        })?;
        if let Some(missing) = manifest
            .as_ref()
            .and_then(|_| semaprax::missing_module_header(&source, &path.display().to_string()))
        {
            return Err(report(&[missing]));
        }
        // A Project admits the explicit text only.
        let print = |text: &str| match &among {
            Some(records) => semaprax::formatted_among(text, &path, records),
            None => format_file(text, &path, explicit),
        };
        let mut canonical = print(&source).map_err(|error| report(&[error]))?;
        if for_people {
            let text = readable::project(&canonical, &path, among.is_some(), print)
                .map_err(|error| report(&[error]))?;
            originals.push(std::mem::replace(&mut canonical, text));
        }
        if compact {
            semaprax::check(&source, &path).map_err(|errors| report(&errors))?;
            canonical = super::editor_buffer::compact_source::canonical(&canonical)?;
        }
        formatted.push(Formatted {
            path,
            source,
            canonical,
        });
    }
    if matches!(output, Output::Print | Output::PrintJson) {
        return readable::print(&formatted, &originals, root.as_deref(), output);
    }
    if output == Output::Batch {
        return preview::batch(&formatted, manifest.as_deref().ok_or(2u8)?);
    }
    if output.json() {
        return preview::check(&formatted, output);
    }
    if check {
        let mut drifted = false;
        for file in &formatted {
            if file.source != file.canonical {
                eprintln!(
                    "{}:{} is not {}",
                    human_path(&file.path),
                    first_differing_line(&file.source, &file.canonical),
                    if for_people {
                        "in the readable layout"
                    } else {
                        "canonically formatted"
                    }
                );
                drifted = true;
            }
        }
        return if drifted { Err(1) } else { Ok(()) };
    }
    for file in formatted.iter().filter(|f| f.source != f.canonical) {
        staged_write::preflight(&file.path).map_err(|error| {
            eprintln!("cannot write {}: {error}", human_path(&file.path));
            1
        })?;
    }
    for file in &formatted {
        if file.source != file.canonical {
            staged_write::replace_file(&file.path, file.canonical.as_bytes()).map_err(|error| {
                eprintln!("cannot write {}: {error}", human_path(&file.path));
                1
            })?;
        }
    }
    Ok(())
}

/// Canonicalize one explicitly selected manifest after the shared parser has
/// validated every schema and semantic constraint. The path guard mirrors the
/// source and project formatter because this mode writes its selected file.
fn format_manifest(
    path: &Path,
    check: bool,
    output: Output,
    report: &impl Fn(&[Diagnostic]) -> u8,
) -> Result<(), u8> {
    reject_symlink_components(path).map_err(|diagnostic| report(&[diagnostic]))?;
    let source = std::fs::read_to_string(path).map_err(|error| {
        report(&[Diagnostic::io(
            "SPX-J102",
            format!(
                "cannot read Project v1 manifest {}: {error}",
                path.display()
            ),
        )
        .at_path(path.display().to_string())
        .with_help(MISSING_MANIFEST_HELP)])
    })?;
    let manifest = ProjectManifest::parse_for_format(&source).map_err(|errors| report(&errors))?;
    let canonical = manifest.to_canonical_toml();
    if output.json() {
        return preview::check(
            &[Formatted {
                path: path.to_path_buf(),
                source,
                canonical,
            }],
            output,
        );
    }
    if source == canonical {
        return Ok(());
    }
    if check {
        eprintln!(
            "{}:{} is not canonically formatted",
            human_path(path),
            first_differing_line(&source, &canonical)
        );
        return Err(1);
    }
    staged_write::replace_file(path, canonical.as_bytes()).map_err(|error| {
        eprintln!("cannot write {}: {error}", human_path(path));
        1
    })
}

/// The one-based line containing the first byte that differs. Comparing bytes
/// is intentional: it also identifies newline-only drift at end of file.
fn first_differing_line(source: &str, canonical: &str) -> usize {
    let prefix = source
        .bytes()
        .zip(canonical.bytes())
        .take_while(|(source, canonical)| source == canonical)
        .count();
    source.as_bytes()[..prefix]
        .iter()
        .filter(|byte| **byte == b'\n')
        .count()
        + 1
}

/// The manifest's source files, in manifest order, relative to its directory.
/// The manifest parser has already required canonical relative `.spx` paths.
fn project_sources(
    manifest_path: &Path,
    report: &impl Fn(&[Diagnostic]) -> u8,
) -> Result<(Vec<PathBuf>, String), u8> {
    reject_symlink_components(manifest_path).map_err(|diagnostic| report(&[diagnostic]))?;
    let manifest_source = std::fs::read_to_string(manifest_path).map_err(|error| {
        report(&[Diagnostic::io(
            "SPX-J102",
            format!(
                "cannot read Project v1 manifest {}: {error}",
                manifest_path.display()
            ),
        )
        .at_path(manifest_path.display().to_string())
        .with_help(MISSING_MANIFEST_HELP)])
    })?;
    let manifest = ProjectManifest::parse(&manifest_source).map_err(|errors| report(&errors))?;
    let root = manifest_path.parent().unwrap_or_else(|| Path::new(""));
    let paths = manifest
        .sources()
        .iter()
        .map(|relative| root.join(relative))
        .collect();
    Ok((paths, manifest_source))
}

/// Formatting is a write-capable Project command, so it rejects the same
/// symlink/reparse aliases as authenticated Project selection. Missing paths
/// are left to the existing read diagnostic.
fn reject_symlink_components(path: &Path) -> Result<(), Diagnostic> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| {
                Diagnostic::io(
                    "SPX-J102",
                    format!("cannot inspect fmt input {}: {error}", human_path(path)),
                )
            })?
            .join(path)
    };
    for component in absolute.ancestors() {
        let Ok(metadata) = std::fs::symlink_metadata(component) else {
            continue;
        };
        if metadata.file_type().is_symlink() || metadata_is_reparse(&metadata) {
            return Err(Diagnostic::io(
                "SPX-J102",
                format!(
                    "fmt input {} traverses a symlink or reparse point at {}",
                    human_path(path),
                    human_path(component)
                ),
            ));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn metadata_is_reparse(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn metadata_is_reparse(_: &std::fs::Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::super::project::strings;
    use super::*;

    #[test]
    fn formatter_grammar_is_closed() {
        assert_eq!(
            parse(&strings(&["source.spx"])).unwrap(),
            FmtOptions {
                input: FmtInput::Source(PathBuf::from("source.spx")),
                check: false,
            }
        );
        assert_eq!(
            parse(&strings(&["source.spx", "--check"])).unwrap(),
            FmtOptions {
                input: FmtInput::Source(PathBuf::from("source.spx")),
                check: true,
            }
        );
        assert_eq!(
            parse(&strings(&["--check", "source.spx"])).unwrap(),
            FmtOptions {
                input: FmtInput::Source(PathBuf::from("source.spx")),
                check: true,
            }
        );
        assert_eq!(
            parse(&strings(&["fixtures/semaprax.toml", "--check"])).unwrap(),
            FmtOptions {
                input: FmtInput::Project(super::super::project::normalize_project_path(
                    PathBuf::from("fixtures/semaprax.toml",)
                ),),
                check: true,
            }
        );
        assert_eq!(
            parse(&strings(&[
                "--manifest",
                "fixtures/semaprax.toml",
                "--check"
            ]))
            .unwrap(),
            FmtOptions {
                input: FmtInput::Manifest(super::super::project::normalize_project_path(
                    PathBuf::from("fixtures/semaprax.toml"),
                )),
                check: true,
            }
        );
        assert_eq!(
            parse(&strings(&[
                "--check",
                "--manifest",
                "fixtures/semaprax.toml"
            ]))
            .unwrap(),
            parse(&strings(&[
                "--manifest",
                "fixtures/semaprax.toml",
                "--check"
            ]))
            .unwrap()
        );
        assert_eq!(
            parse(&strings(&["--explicit", "source.spx", "--check"])).unwrap(),
            FmtOptions {
                input: FmtInput::Explicit(PathBuf::from("source.spx")),
                check: true,
            }
        );
        for malformed in [
            &[][..],
            &["--explicit"][..],
            &["--explicit", "semaprax.toml"][..],
            &["--explicit", "--compact", "source.spx"][..],
            &["--explicit", "source.spx", "--check", "--check"][..],
            &["--check"][..],
            &["--unknown"][..],
            &["source.spx", "extra"][..],
            &["source.spx", "--unknown"][..],
            &["source.spx", "--check", "--check"][..],
            &["--manifest"][..],
            &["--manifest", "source.spx"][..],
            &["--manifest", "fixtures/semaprax.toml", "extra"][..],
        ] {
            assert!(parse(&strings(malformed)).is_err(), "{malformed:?}");
        }
    }

    fn scratch_manifest(label: &str, source: &str) -> (PathBuf, PathBuf) {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "semaprax-fmt-manifest-{label}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        let directory = std::fs::canonicalize(directory).unwrap();
        let path = directory.join("semaprax.toml");
        std::fs::write(&path, source).unwrap();
        (directory, path)
    }

    const CANONICAL_TABLE_MANIFEST: &str = "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"fmt-layout\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"fmt.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"fmt.tests\"]\n\n[exports]\nweb = [\"fmt.app.main\"]\n";

    const NONCANONICAL_TABLE_MANIFEST: &str = "schema = \"semaprax.manifest.v1\"\n\n[modules]\ntests = [\"fmt.tests\"]\nsources = [\"src/app.spx\", \"src/tests.spx\"]\nentry = \"fmt.app\"\n\n[package]\nversion = \"0.1.0\"\nname = \"fmt-layout\"\n\n[exports]\nweb = [\"fmt.app.main\"]\n";

    #[test]
    fn explicit_file_keeps_project_record_modes_and_comments() {
        let (root, _) = scratch_manifest("explicit", CANONICAL_TABLE_MANIFEST);
        let src = root.join("src");
        std::fs::create_dir(&src).unwrap();
        let data = r#"module fmt.tests;
@id("fmt.tests.person") record Person { @id("fmt.tests.name") name: string, @id("fmt.tests.age") age: i64, }
"#;
        let main = r#"module fmt.app;
use type @id("fmt.tests.person") from fmt.tests as Person;

// Preserve this note.
@id("fmt.app.age")
fn age(p: Person) -> i64 { p.age }
"#;
        let app = src.join("app.spx");
        let sibling = src.join("tests.spx");
        std::fs::write(&app, main).unwrap();
        std::fs::write(&sibling, data).unwrap();
        let options = parse(&strings(&["--explicit", app.to_str().unwrap()])).unwrap();
        run(options, Output::Human, |errors| panic!("{errors:?}")).unwrap();
        let text = std::fs::read_to_string(&app).unwrap();
        assert!(text.contains("fn age(p: borrow Person)"), "{text}");
        assert_eq!(text.matches("// Preserve this note.").count(), 1);
        assert_eq!(text, formatted_at(main, &app).unwrap());
        assert_eq!(std::fs::read_to_string(sibling).unwrap(), data);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn manifest_formatter_checks_without_writing_then_emits_exact_canonical_layout() {
        let (directory, path) = scratch_manifest("canonicalize", NONCANONICAL_TABLE_MANIFEST);
        assert_eq!(
            ProjectManifest::parse(NONCANONICAL_TABLE_MANIFEST).unwrap_err()[0].code,
            "SPX-J100"
        );
        let options = parse(&strings(&["--manifest", path.to_str().unwrap(), "--check"])).unwrap();
        assert_eq!(run(options, Output::Human, |_| 1), Err(1));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            NONCANONICAL_TABLE_MANIFEST
        );

        let options = parse(&strings(&["--manifest", path.to_str().unwrap()])).unwrap();
        run(options, Output::Human, |_| 1).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            CANONICAL_TABLE_MANIFEST
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn manifest_formatter_refuses_invalid_semantics_without_writing() {
        let invalid = NONCANONICAL_TABLE_MANIFEST.replace(
            "sources = [\"src/app.spx\", \"src/tests.spx\"]",
            "sources = [\"src/app.spx\"]",
        );
        let (directory, path) = scratch_manifest("invalid", &invalid);
        let options = parse(&strings(&["--manifest", path.to_str().unwrap()])).unwrap();
        let status = run(options, Output::Human, |diagnostics| {
            assert!(diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message.contains("2..=16")));
            7
        });
        assert_eq!(status, Err(7));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), invalid);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn ordinary_project_fmt_uses_canonical_manifest_and_preserves_its_bytes() {
        let (directory, manifest_path) =
            scratch_manifest("project-preserves", CANONICAL_TABLE_MANIFEST);
        let source_dir = directory.join("src");
        std::fs::create_dir(&source_dir).unwrap();
        std::fs::write(
            source_dir.join("app.spx"),
            include_str!("../../examples/calculator-project/src/app.spx"),
        )
        .unwrap();
        std::fs::write(
            source_dir.join("tests.spx"),
            include_str!("../../examples/calculator-project/src/tests.spx"),
        )
        .unwrap();

        let options = parse(&[manifest_path.to_string_lossy().into_owned()]).unwrap();
        run(options, Output::Human, |_| 1).unwrap();
        let options = parse(&[directory.to_string_lossy().into_owned()]).unwrap();
        run(options, Output::Human, |_| 1).unwrap();
        assert_eq!(
            std::fs::read_to_string(&manifest_path).unwrap(),
            CANONICAL_TABLE_MANIFEST
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn ordinary_project_fmt_refuses_noncanonical_manifest_before_writing_sources() {
        let (directory, manifest_path) =
            scratch_manifest("project-rejects-layout", NONCANONICAL_TABLE_MANIFEST);
        let source_dir = directory.join("src");
        std::fs::create_dir(&source_dir).unwrap();
        let app_path = source_dir.join("app.spx");
        let tests_path = source_dir.join("tests.spx");
        let app_before = include_str!("../../examples/calculator-project/src/app.spx");
        let tests_before = include_str!("../../examples/calculator-project/src/tests.spx");
        std::fs::write(&app_path, app_before).unwrap();
        std::fs::write(&tests_path, tests_before).unwrap();

        let options = parse(&[manifest_path.to_string_lossy().into_owned()]).unwrap();
        let status = run(options, Output::Human, |diagnostics| {
            assert!(diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "SPX-J100"));
            7
        });
        assert_eq!(status, Err(7));
        assert_eq!(
            std::fs::read_to_string(&manifest_path).unwrap(),
            NONCANONICAL_TABLE_MANIFEST
        );
        assert_eq!(std::fs::read_to_string(app_path).unwrap(), app_before);
        assert_eq!(std::fs::read_to_string(tests_path).unwrap(), tests_before);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    fn create_file_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    #[cfg(windows)]
    fn create_file_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::windows::fs::symlink_file(target, link)
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn manifest_formatter_rejects_symlink_path_without_writing() {
        let (directory, target) = scratch_manifest("symlink-target", NONCANONICAL_TABLE_MANIFEST);
        let alias_dir = directory.join("alias");
        std::fs::create_dir(&alias_dir).unwrap();
        let alias = alias_dir.join("semaprax.toml");
        if let Err(error) = create_file_symlink(&target, &alias) {
            #[cfg(windows)]
            if error.kind() == std::io::ErrorKind::PermissionDenied {
                std::fs::remove_dir_all(directory).unwrap();
                return;
            }
            panic!("cannot create test manifest symlink: {error}");
        }

        let options = parse(&strings(&["--manifest", alias.to_str().unwrap()])).unwrap();
        let status = run(options, Output::Human, |diagnostics| {
            assert!(diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "SPX-J102"));
            7
        });
        assert_eq!(status, Err(7));
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            NONCANONICAL_TABLE_MANIFEST
        );
        assert!(std::fs::symlink_metadata(&alias)
            .unwrap()
            .file_type()
            .is_symlink());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn differing_line_includes_content_and_eof_drift() {
        assert_eq!(first_differing_line("same\nold\n", "same\nnew\n"), 2);
        assert_eq!(first_differing_line("same\n", "same"), 1);
        assert_eq!(first_differing_line("same", "same\n"), 1);
    }

    #[test]
    fn directory_operand_selects_the_manifest_inside_it() {
        let directory = std::env::temp_dir().join(format!(
            "semaprax-fmt-directory-operand-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let expected = directory.join(super::super::project::DEFAULT_MANIFEST);
        assert_eq!(
            parse(&[directory.to_string_lossy().into_owned()]).unwrap(),
            FmtOptions {
                input: FmtInput::Project(expected.clone()),
                check: false,
            }
        );
        // A missing path is still a source operand; nothing is probed further.
        let missing = directory.join("missing.spx");
        assert_eq!(
            parse(&[missing.to_string_lossy().into_owned()])
                .unwrap()
                .input,
            FmtInput::Source(missing)
        );
        std::fs::remove_dir(&directory).unwrap();
    }
}
