//! Project selection for the bounded `context` command.

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::Path;

use semaprax::diagnostic::Diagnostic;
use semaprax::{project, workspace_analysis};
use serde_json::Value;

use super::super::options::{project_context_options, ParsedContextOptions};
use super::project::is_project_manifest;

const SCHEMA_V1: &str = "semaprax.project-agent-context.v1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Projection {
    #[default]
    Standard,
    Candidates,
    Indexed,
}

pub(crate) fn split_context_options(
    args: &[String],
) -> Result<(Vec<String>, Option<String>, Projection), u8> {
    let mut plain = args.get(..3).unwrap_or(args).to_vec();
    let mut index_path = None;
    let mut projection = Projection::Standard;
    let mut cursor = 3;
    while cursor < args.len() {
        let option = &args[cursor];
        if matches!(option.as_str(), "--candidates" | "--indexed") {
            let selected = if option == "--candidates" {
                Projection::Candidates
            } else {
                Projection::Indexed
            };
            if projection == selected {
                eprintln!("context {option} may be supplied only once");
                return Err(2);
            }
            if projection != Projection::Standard {
                eprintln!("context --indexed cannot be combined with --candidates");
                return Err(2);
            }
            projection = selected;
            cursor += 1;
            continue;
        }
        let value = args.get(cursor + 1).ok_or_else(|| {
            eprintln!("context option `{option}` requires a value");
            2
        })?;
        if option == "--rust-index" {
            if index_path.replace(value.clone()).is_some()
                || value.is_empty()
                || value.starts_with('-')
            {
                eprintln!("context --rust-index requires one nonempty file path");
                return Err(2);
            }
        } else {
            plain.extend([option.clone(), value.clone()]);
        }
        cursor += 2;
    }
    if projection == Projection::Candidates && index_path.is_none() {
        eprintln!("context --candidates requires --rust-index");
        return Err(2);
    }
    if projection == Projection::Indexed && index_path.is_some() {
        eprintln!("context --indexed cannot be combined with --rust-index");
        return Err(2);
    }
    Ok((plain, index_path, projection))
}

fn read_index(path: &Path) -> Result<Vec<u8>, Vec<Diagnostic>> {
    let file = std::fs::File::open(path).map_err(|error| {
        vec![Diagnostic::io(
            "SPX-I001",
            format!(
                "cannot read prepared Rust index `{}`: {error}",
                path.display()
            ),
        )]
    })?;
    let mut bytes = Vec::new();
    file.take(semaprax::rust_api_index::MAX_INDEX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| {
            vec![Diagnostic::io(
                "SPX-I001",
                format!(
                    "cannot read prepared Rust index `{}`: {error}",
                    path.display()
                ),
            )]
        })?;
    if bytes.len() > semaprax::rust_api_index::MAX_INDEX_BYTES {
        return Err(vec![Diagnostic::io(
            "SPX-B148",
            "prepared Rust API index exceeds its byte bound",
        )]);
    }
    Ok(bytes)
}

pub(crate) fn candidates(
    path: &Path,
    prefix: &str,
    arguments: &[String],
    options: &ParsedContextOptions,
    index_path: &Path,
    report: impl Fn(&[Diagnostic]) -> u8,
) -> Result<String, u8> {
    if is_project_manifest(path)
        || path.extension().is_none_or(|extension| extension != "spx")
        || !path.is_file()
    {
        eprintln!("context --candidates requires one saved .spx source file");
        return Err(2);
    }
    if arguments
        .iter()
        .any(|argument| argument != "--max-bytes" && argument.parse::<usize>().is_err())
    {
        eprintln!("context --candidates accepts only --max-bytes N");
        return Err(2);
    }
    let bytes = read_index(index_path).map_err(|errors| report(&errors))?;
    semaprax::rust_api_context::prepared_rust_api_candidates_json(
        &bytes,
        prefix,
        options.max_bytes(),
    )
    .map_err(|errors| report(&errors))
}

fn invalid_projection() -> Vec<Diagnostic> {
    vec![Diagnostic::io(
        "SPX-G004",
        "authenticated Project context cannot form its compact projection",
    )]
}

fn member<'a>(value: &'a Value, name: &str) -> Result<&'a Value, Vec<Diagnostic>> {
    value
        .as_object()
        .and_then(|object| object.get(name))
        .ok_or_else(invalid_projection)
}

mod indexed;
#[cfg(test)]
mod projection_tests;

// Value's compact Display writes escaped fragments directly into this sink.
// After the first excess byte, discard the prefix but finish all validation
// and count the entire projection for the exact SPX-G004 diagnostic.
#[derive(Default)]
struct Output {
    limit: usize,
    required: usize,
    text: String,
    #[cfg(test)]
    peak_capacity: usize,
}

impl std::fmt::Write for Output {
    fn write_str(&mut self, fragment: &str) -> std::fmt::Result {
        self.required = self
            .required
            .checked_add(fragment.len())
            .ok_or(std::fmt::Error)?;
        if self.required > self.limit {
            if self.text.capacity() != 0 {
                self.text = String::new();
            }
            return Ok(());
        }
        if self.required > self.text.capacity() {
            let capacity = self
                .text
                .capacity()
                .saturating_mul(2)
                .max(256)
                .max(self.required)
                .min(self.limit);
            self.text
                .try_reserve_exact(capacity - self.text.len())
                .map_err(|_| std::fmt::Error)?;
            #[cfg(test)]
            {
                self.peak_capacity = self.peak_capacity.max(self.text.capacity());
            }
        }
        self.text.push_str(fragment);
        Ok(())
    }
}

fn rows(out: &mut Output, values: &Value, fields: &[&str]) -> Result<(), Vec<Diagnostic>> {
    for (i, row) in values
        .as_array()
        .ok_or_else(invalid_projection)?
        .iter()
        .enumerate()
    {
        out.write_str(if i == 0 { "[" } else { ",[" })
            .map_err(|_| invalid_projection())?;
        for (index, field) in fields.iter().enumerate() {
            let separator = if index == 0 { "" } else { "," };
            write!(out, "{separator}{}", member(row, field)?).map_err(|_| invalid_projection())?;
        }
        out.write_char(']').map_err(|_| invalid_projection())?;
    }
    Ok(())
}

fn render(full: &Value, out: &mut Output) -> Result<(), Vec<Diagnostic>> {
    render_with(full, out, SCHEMA_V1, |out, _, edges| {
        rows(
            out,
            edges,
            &[
                "kind",
                "caller",
                "target",
                "caller_path",
                "target_path",
                "site",
                "expression",
            ],
        )
    })
}

fn render_with(
    full: &Value,
    out: &mut Output,
    schema: &str,
    edges: impl FnOnce(&mut Output, &Value, &Value) -> Result<(), Vec<Diagnostic>>,
) -> Result<(), Vec<Diagnostic>> {
    if member(full, "schema")? != "semaprax.project-semantic-context.v1" {
        return Err(invalid_projection());
    }
    let target = member(full, "target")?;
    let query = member(full, "query")?;
    let max_bytes = out.limit;
    write!(
        out,
        r#"{{"schema":"{schema}","project_revision":{},"graph_revision":{},"context_revision":{},"target":[{},{},{},{}],"query":[{},{},{max_bytes},{},{}],"nodes":["#,
        member(full, "project_revision")?,
        member(full, "project_graph_digest")?,
        member(full, "artifact_digest")?,
        member(target, "id")?,
        member(target, "declaration_kind")?,
        member(target, "path")?,
        member(target, "module")?,
        member(query, "direction")?,
        member(query, "depth")?,
        member(query, "max_nodes")?,
        member(query, "max_bytes")?,
    ).map_err(|_| invalid_projection())?;
    let nodes = member(full, "nodes")?;
    rows(
        out,
        nodes,
        &[
            "id",
            "kind",
            "declaration_kind",
            "path",
            "module",
            "minimum_depth",
            "reached_by",
        ],
    )?;
    out.write_str(r#"],"edges":["#)
        .map_err(|_| invalid_projection())?;
    edges(out, nodes, member(full, "edges")?)?;
    let budget = member(full, "budget")?;
    write!(
        out,
        r#"],"truncation":{},"frontier":{},"budget":[{},{},{}],"authority":false}}"#,
        member(full, "truncation")?,
        member(full, "frontier")?,
        member(budget, "used_nodes")?,
        member(budget, "used_edges")?,
        member(budget, "used_depth")?,
    )
    .map_err(|_| invalid_projection())
}

fn compact(full: &str, max_bytes: usize) -> Result<String, Vec<Diagnostic>> {
    compact_with(full, max_bytes, render)
}

fn compact_indexed(full: &str, max_bytes: usize) -> Result<String, Vec<Diagnostic>> {
    compact_with(full, max_bytes, |full, out| {
        render_with(
            full,
            out,
            "semaprax.project-agent-context.v2",
            indexed::edges,
        )
    })
}

fn compact_with(
    full: &str,
    max_bytes: usize,
    renderer: impl FnOnce(&Value, &mut Output) -> Result<(), Vec<Diagnostic>>,
) -> Result<String, Vec<Diagnostic>> {
    let full: Value = serde_json::from_str(full).map_err(|_| invalid_projection())?;
    let mut out = Output {
        limit: max_bytes,
        ..Output::default()
    };
    renderer(&full, &mut out)?;
    if out.required > max_bytes {
        return Err(vec![Diagnostic::io(
            "SPX-G004",
            format!(
                "Project context requires {} output bytes but max_bytes is {max_bytes}",
                out.required
            ),
        )]);
    }
    Ok(out.text)
}

/// Render Project context or a focused Rust import view, returning `None` for
/// source inputs handled by the ordinary verified context path.
pub(crate) fn project(
    path: &Path,
    symbol: &str,
    arguments: &[String],
    options: &ParsedContextOptions,
    rust_index: Option<&Path>,
    projection: Projection,
    report: impl Fn(&[Diagnostic]) -> u8,
) -> Result<Option<String>, u8> {
    if !is_project_manifest(path) {
        if projection == Projection::Indexed {
            eprintln!("context --indexed requires a Project directory or manifest");
            return Err(2);
        }
        let source = match std::fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) => {
                return Err(report(&[Diagnostic::io(
                    "SPX-I001",
                    format!("cannot read `{}`: {error}", path.display()),
                )]));
            }
        };
        let program = match semaprax::parse(&source, path) {
            Ok(program) => program,
            // Let the ordinary checked route report parse failures once.
            Err(_) => return Ok(None),
        };
        let projection = if let Some(index_path) = rust_index {
            let bytes = read_index(index_path).map_err(|errors| report(&errors))?;
            semaprax::rust_api_context::prepared_selected_rust_import_context_json(
                &program,
                symbol,
                &bytes,
                options.max_bytes(),
            )
        } else {
            semaprax::rust_api_context::selected_rust_import_context_json(
                &program,
                symbol,
                options.max_bytes(),
            )
            .and_then(|selected| match selected {
                Some(_) => Ok(selected),
                None => semaprax::rust_api_context::native_rust_callback_context_json(
                    &program,
                    symbol,
                    options.max_bytes(),
                ),
            })
        }
        .map_err(|errors| report(&errors))?;
        if projection.is_some()
            && arguments.iter().any(|argument| {
                matches!(
                    argument.as_str(),
                    "--depth" | "--max-nodes" | "--filters" | "--direction"
                )
            })
        {
            eprintln!("selected Rust import context does not accept graph traversal options");
            return Err(2);
        }
        if projection.is_some() {
            return Ok(projection);
        }
        if rust_index.is_some() {
            eprintln!(
                "context --rust-index requires a declared selected Rust import identity or path"
            );
            return Err(2);
        }
        return Ok(None);
    }
    if rust_index.is_some() {
        eprintln!("context --rust-index requires one .spx source file");
        return Err(2);
    }
    if arguments.iter().any(|argument| argument == "--filters") {
        eprintln!("context --filters is unavailable for Project inputs");
        return Err(2);
    }
    let max_bytes = options.max_bytes();
    let options = project_context_options(options)?;
    let full = project::with_authenticated_project(path, |snapshot| {
        snapshot.semantic_context(
            workspace_analysis::WorkspaceAnalysisTargetKind::Declaration,
            symbol,
            options,
        )
    })
    .map_err(|errors| report(&errors))?;
    let output = if projection == Projection::Indexed {
        compact_indexed(&full, max_bytes)
    } else {
        compact(&full, max_bytes)
    };
    output.map(Some).map_err(|errors| report(&errors))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_cli_projects_selected_import_setup_without_tools() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "semaprax-selected-context-{}-{nonce}.spx",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"module test.context_cli;

@id("rust.host")
interface RustHost permits { regex.read } {
    @id("rust.host.is_match")
    import rust selected fn is_match from "regex::Regex::is_match"
        effects { regex.read }
        failure infallible;
}
@id("rust.host.main") fn main() -> i64 { 0 }
"#,
        )
        .unwrap();
        let options = ParsedContextOptions::V1(semaprax::graph::AgentContextOptions::default());
        let output = project(
            &path,
            "rust.host.is_match",
            &[],
            &options,
            None,
            Projection::Standard,
            |_| 1,
        )
        .unwrap()
        .expect("selected import gets setup status before ordinary verification");
        let value: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(value["index"]["status"], "index_unprepared");
        assert_eq!(value["authority"]["tool_invocation"], false);
        assert!(output.len() <= 4096);
        let index = semaprax::rust_api_index::RustApiIndex::admit_extractor_output(include_bytes!(
            "../../crates/semaprax-rust-api-index/fixtures/regex-1.13.1-index-envelope.json"
        ))
        .unwrap();
        let index_path = path.with_extension("index.json");
        std::fs::write(&index_path, index.canonical_json()).unwrap();
        let prepared = project(
            &path,
            "regex::Regex::is_match",
            &[],
            &options,
            Some(&index_path),
            Projection::Standard,
            |_| 1,
        )
        .unwrap()
        .unwrap();
        let value: Value = serde_json::from_str(&prepared).unwrap();
        assert_eq!(value["index"]["status"], "prepared_metadata");
        assert_eq!(value["selected_import"]["support"], "supported");
        assert_eq!(value["package"]["cargo_alias"], "regex_alias");
        assert_eq!(value["authority"]["tool_invocation"], false);
        assert!(prepared.len() <= 4096);
        let candidates =
            candidates(&path, "regex::Regex::", &[], &options, &index_path, |_| 1).unwrap();
        let value: Value = serde_json::from_str(&candidates).unwrap();
        assert_eq!(value["schema"], "semaprax.rust-api-candidates.v1");
        assert_eq!(value["authority"]["tool_invocation"], false);
        assert!(value["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["path"] == "regex::Regex::is_match"));
        assert!(candidates.len() <= 4096);
        assert_eq!(
            project(
                &path,
                "rust.host.main",
                &[],
                &options,
                Some(&index_path),
                Projection::Standard,
                |_| 1
            )
            .unwrap_err(),
            2
        );
        std::fs::remove_file(index_path).unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn rust_index_option_is_unique_and_leaves_graph_options_for_the_existing_parser() {
        let args = [
            "context",
            "file.spx",
            "rust.host.method",
            "--max-bytes",
            "4096",
            "--rust-index",
            "index.json",
        ]
        .map(str::to_owned);
        let (plain, index, projection) = split_context_options(&args).unwrap();
        assert_eq!(
            plain,
            [
                "context",
                "file.spx",
                "rust.host.method",
                "--max-bytes",
                "4096"
            ]
        );
        assert_eq!(index.as_deref(), Some("index.json"));
        assert_eq!(projection, Projection::Standard);
        let with_candidates = [
            "context",
            "file.spx",
            "regex::",
            "--rust-index",
            "index.json",
            "--candidates",
        ]
        .map(str::to_owned);
        assert_eq!(
            split_context_options(&with_candidates).unwrap().2,
            Projection::Candidates
        );
        let duplicate = [
            "context",
            "file.spx",
            "id",
            "--rust-index",
            "one",
            "--rust-index",
            "two",
        ]
        .map(str::to_owned);
        assert_eq!(split_context_options(&duplicate).unwrap_err(), 2);
    }
}
