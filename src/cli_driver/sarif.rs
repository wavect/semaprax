//! `check [<input>] [--lint [--fatal-warnings]] --sarif`: the diagnostics of
//! `check` and `check --lint` as one SARIF 2.1.0 document. Exit status is that
//! of the same command without `--sarif`.
use super::{cli, lint, Diagnostic, Severity};
use semaprax::project::ProjectProgram;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

#[path = "sarif/render.rs"]
mod render;
use render::{Fix, MAX_SOURCE};

const USAGE: &str = "expected semaprax check [<input>] [--lint [--fatal-warnings]] --sarif";

pub(super) fn selected(args: &[String]) -> bool {
    args.iter().skip(1).any(|argument| argument == "--sarif")
}

#[derive(Default)]
struct Report {
    /// Path and text of each source that a row may name.
    sources: BTreeMap<String, String>,
    diagnostics: Vec<Diagnostic>,
    fixes: Vec<Option<Fix>>,
    failed: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let (mut lint, mut fatal, mut sarif) = (0, 0, 0);
    let rest: Vec<String> = args[1..]
        .iter()
        .filter(|argument| {
            let seen = match argument.as_str() {
                "--lint" => &mut lint,
                "--fatal-warnings" => &mut fatal,
                "--sarif" => &mut sarif,
                _ => return true,
            };
            *seen += 1;
            false
        })
        .cloned()
        .collect();
    if sarif != 1 || lint > 1 || fatal > lint || rest.iter().any(|argument| argument == "--json") {
        eprintln!("{USAGE}");
        return Err(2);
    }
    let (lint, fatal) = (lint == 1, fatal == 1);
    let report = match cli::project::parse_check_options(&rest)?.input {
        cli::project::CheckInput::Source(path) => file(&path, lint, fatal),
        cli::project::CheckInput::Project(manifest) => project_report(&manifest, None, lint, fatal),
    };
    let sources: Vec<_> = report
        .sources
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let bytes = render::render(&sources, &report.diagnostics, &report.fixes).map_err(|reason| {
        eprintln!("SARIF report failed: {reason}");
        2u8
    })?;
    let mut out = std::io::stdout().lock();
    out.write_all(&bytes)
        .and_then(|()| out.flush())
        .map_err(|_| 1u8)?;
    if report.failed {
        Err(1)
    } else {
        Ok(())
    }
}

fn read(path: &Path) -> std::io::Result<String> {
    if path.metadata()?.len() > MAX_SOURCE {
        return Err(std::io::Error::other("source exceeds bound"));
    }
    std::fs::read_to_string(path)
}

fn file(path: &Path, lint: bool, fatal: bool) -> Report {
    let mut report = Report::default();
    let label = path.display().to_string();
    let text = match read(path) {
        Ok(text) => text,
        Err(error) => {
            let message = format!("cannot read {label}: {error}");
            report.diagnostics = vec![Diagnostic::io("SPX-I001", message)];
            report.failed = true;
            return report;
        }
    };
    report.sources.insert(label.clone(), text.clone());
    let program = match semaprax::parse(&text, path) {
        Ok(program) => program,
        Err(error) => {
            report.diagnostics = vec![error];
            errors_with_fixes(&mut report, &text, path);
            return report;
        }
    };
    // A file that imports is linted with its Project, as `--lint` does.
    if lint && !program.module_uses.is_empty() {
        if let Some(manifest) = lint::manifest_of(path) {
            return project_report(&manifest, Some(path), lint, fatal);
        }
    }
    let analysis = semaprax::verify::analyze(&program);
    report.diagnostics = analysis.diagnostics;
    errors_with_fixes(&mut report, &text, path);
    let Some(resolved) = analysis.resolved else {
        return report;
    };
    // The refuted clauses that `check` and `check --lint` report.
    if !report.failed {
        for warning in lint::file_refutations(&program.path, &text, &resolved) {
            report.fixes.push(None);
            report.diagnostics.push(warning);
        }
    }
    if !lint {
        return report;
    }
    let (warnings, _) = lint::file(&program, &resolved, &text, usize::MAX);
    let fixes: BTreeMap<_, _> = lint::file_fixes(&label, &text, 0..text.len())
        .iter()
        .map(|fix| {
            let edits = fix
                .edits()
                .map(|(start, end, new)| (start, end, new.to_owned()))
                .collect();
            let description = fix.title().to_owned();
            (fix.finding(), Fix { description, edits })
        })
        .collect();
    report.failed |= fatal && !(warnings.is_empty() && report.diagnostics.is_empty());
    let mut fixes = fixes;
    for warning in warnings {
        let fix = warning
            .span
            .and_then(|span| fixes.remove(&(warning.code, span.start, span.end)));
        report.fixes.push(fix);
        report.diagnostics.push(warning);
    }
    report
}

/// Give each row the checked fix that `--json` attaches to it.
fn errors_with_fixes(report: &mut Report, text: &str, path: &Path) {
    report.failed = report
        .diagnostics
        .iter()
        .any(|row| row.severity == Severity::Error);
    let attached = cli::editor_buffer::attach::attach(text, path, &report.diagnostics);
    report.fixes = attached.into_iter().map(|fix| suggestion(&fix?)).collect();
}

fn suggestion(fix: &serde_json::Value) -> Option<Fix> {
    let edits = fix["edits"]
        .as_array()?
        .iter()
        .map(|edit| {
            let at = |name: &str| usize::try_from(edit[name].as_u64()?).ok();
            let new = edit["replacement"].as_str()?.to_owned();
            Some((at("start")?, at("end")?, new))
        })
        .collect::<Option<_>>()?;
    let description = fix["review"].as_str().map_or_else(
        || "Apply the checked edit".to_owned(),
        |review| format!("Apply the checked edit after review: {review}"),
    );
    Some(Fix { description, edits })
}

/// The path of a row as a source of the Project, relative to its root.
fn relative(root: &Path, path: &str) -> String {
    let path = Path::new(path);
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

fn project_report(manifest: &Path, only: Option<&Path>, lint: bool, fatal: bool) -> Report {
    let root = manifest
        .parent()
        .map_or_else(PathBuf::new, Path::to_path_buf);
    let root = root.canonicalize().unwrap_or(root);
    let selected = only.map(|path| path.canonicalize().ok());
    let chosen = {
        let root = root.clone();
        let selected = selected.clone();
        move |path: &str| {
            selected.as_ref().is_none_or(|only| {
                only.as_ref()
                    .is_some_and(|only| root.join(path).canonicalize().ok().as_ref() == Some(only))
            })
        }
    };
    let linted = lint.then(|| (Box::new(chosen) as lint::Chosen, usize::MAX));
    let (checked, observed) = lint::observing(linted, || {
        semaprax::project::with_authenticated_project_reporting(
            manifest,
            |snapshot| {
                snapshot.check()?;
                let sources: Vec<_> = snapshot
                    .sources()
                    .iter()
                    .map(|source| (source.path().to_owned(), source.source().to_owned()))
                    .collect();
                let rows = if lint {
                    Vec::new()
                } else {
                    cli::project_lock::check_contracts(snapshot)?
                };
                Ok((sources, rows))
            },
            |errors| cli::manifest_hint::hint_missing_manifest(errors, manifest),
        )
    });
    let checked = match checked {
        Err(failure)
            if failure.reported().is_some_and(ProjectProgram::may_follow)
                && selected.as_ref().is_none_or(Option::is_some) =>
        {
            let errors = failure.into_legacy_unfunded();
            ProjectProgram::with_after_refusal(manifest, errors, |linked| {
                let rows = if lint {
                    lint::joined_warnings(
                        &linked,
                        selected.as_ref().and_then(Option::as_deref),
                        usize::MAX,
                    )?
                } else {
                    let mut rows = linked.warnings().to_vec();
                    rows.extend(lint::joined_refutations(&linked));
                    rows
                };
                let sources = linked
                    .joined_sources()
                    .iter()
                    .map(|source| (source.path.to_owned(), source.text().to_owned()))
                    .collect();
                Ok((sources, rows))
            })
        }
        other => other
            .map_err(|failure| failure.into_legacy_unfunded())
            .and_then(|(sources, mut rows)| {
                if let Some(read) = observed {
                    rows.extend(read?.rows);
                }
                Ok((sources, rows))
            }),
    };
    let mut report = Report::default();
    let (mut sources, mut rows) = match checked {
        Ok((sources, rows)) => {
            report.failed = fatal && !rows.is_empty();
            (sources.into_iter().collect::<BTreeMap<_, _>>(), rows)
        }
        Err(errors) => {
            report.failed = true;
            (BTreeMap::new(), errors)
        }
    };
    // Only the sources that a row names, so that other files cannot change the
    // bytes.
    for row in &mut rows {
        let Some(path) = row.path.as_deref().map(|path| relative(&root, path)) else {
            // Without a path there is no place to point at.
            row.span = None;
            continue;
        };
        let text = report.sources.entry(path.clone()).or_insert_with(|| {
            sources
                .remove(&path)
                .or_else(|| read(&root.join(&path)).ok())
                .unwrap_or_default()
        });
        // A span into an unread file has no lines and columns.
        if text.is_empty() {
            row.span = None;
        }
        row.path = Some(path);
    }
    report.diagnostics = rows;
    report
}
