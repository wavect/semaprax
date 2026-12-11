use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};

#[path = "support/temp_dir.rs"]
mod temp_dir;
use temp_dir::TempDir;

use semaprax::graph::{
    self, AgentContextFilter, AgentContextOptions, MAX_AGENT_CONTEXT_BYTES, MIN_AGENT_CONTEXT_BYTES,
};
use semaprax::parse;

const SOURCE: &str = r#"
module test.agent_context;
permit { clock.read }

@id("ctx.leaf")
fn leaf(value: i64) -> i64 uses { clock.read } { value + 1 }

@id("ctx.left")
fn left(value: i64) -> i64 uses { clock.read } { leaf(value) }

@id("ctx.right")
fn right(value: i64) -> i64 uses { clock.read } requires value >= 0 { leaf(value) }

@id("ctx.root")
fn root(value: i64) -> i64 uses { clock.read } ensures result >= value {
    left(value) + right(value)
}

@id("app.main")
fn main() -> i64 uses { clock.read } { root(40) }
"#;

fn document(json: &str) -> Value {
    serde_json::from_str(json).expect("agent-context JSON document")
}

fn program() -> semaprax::ast::Program {
    parse(SOURCE, Path::new("agent-context.spx")).unwrap()
}

fn options(
    depth: usize,
    max_bytes: usize,
    max_nodes: usize,
    filters: &[AgentContextFilter],
) -> AgentContextOptions {
    AgentContextOptions::new(depth, max_bytes, max_nodes, filters.iter().copied()).unwrap()
}

#[test]
fn canonical_agent_context_v1_matches_golden_and_replays_exactly() {
    let program = program();
    let options = options(
        0,
        4096,
        8,
        &[
            AgentContextFilter::Effects,
            AgentContextFilter::Targets,
            AgentContextFilter::Tests,
        ],
    );
    let first = graph::agent_context_json(&program, "ctx.root", &options)
        .unwrap()
        .unwrap();
    let second = graph::agent_context_json(&program, "ctx.root", &options)
        .unwrap()
        .unwrap();
    assert_eq!(first, second);
    assert_eq!(
        format!("{first}\n"),
        include_str!("snapshots/agent_context.v1.json")
    );
    let envelope = document(&first);
    assert_eq!(envelope["budget"]["used_bytes"], first.len());
    assert_eq!(
        envelope["truncation"]["reasons"],
        json!(["depth", "unavailable_filters"])
    );
    assert_eq!(
        envelope["filter_support"]["unavailable"],
        json!(["targets", "tests"])
    );
}

#[test]
fn budgets_emit_exact_counts_reasons_and_reexpandable_frontier() {
    let program = program();
    let bounded = options(1, 4096, 1, &[AgentContextFilter::Effects]);
    let json = graph::agent_context_json(&program, "ctx.root", &bounded)
        .unwrap()
        .unwrap();
    assert!(json.len() <= bounded.max_bytes());
    let envelope = document(&json);
    assert_eq!(envelope["budget"]["used_bytes"], json.len());
    assert_eq!(envelope["budget"]["used_nodes"], 1);
    assert_eq!(
        envelope["truncation"]["reasons"],
        json!(["depth", "max_nodes"])
    );
    for id in ["ctx.left", "ctx.right"] {
        let frontier = declaration(&envelope, "frontier", id);
        assert_eq!(frontier["kind"], "function");
        assert_eq!(frontier["reasons"], json!(["max_nodes"]));
        assert_eq!(frontier["resume"]["symbol"], id);
        let expanded = graph::agent_context_json(&program, id, &bounded)
            .unwrap()
            .unwrap();
        let expanded = document(&expanded);
        assert_eq!(expanded["root"], id);
        assert_eq!(declaration(&expanded, "facts", id)["kind"], "function");
    }

    let meaning = parse(
        include_str!("../examples/meaning.spx"),
        Path::new("meaning.spx"),
    )
    .unwrap();
    let byte_bounded = options(
        1,
        MIN_AGENT_CONTEXT_BYTES,
        8,
        &[
            AgentContextFilter::Contracts,
            AgentContextFilter::Ownership,
            AgentContextFilter::Effects,
            AgentContextFilter::Types,
        ],
    );
    let json = graph::agent_context_json(&meaning, "app.main", &byte_bounded)
        .unwrap()
        .unwrap();
    assert!(json.len() <= MIN_AGENT_CONTEXT_BYTES);
    let envelope = document(&json);
    assert_eq!(envelope["budget"]["used_bytes"], json.len());
    assert_eq!(envelope["truncation"]["reasons"], json!(["max_bytes"]));
    assert!(envelope["truncation"]["omitted_fact_bytes"].is_u64());
    assert_eq!(
        declaration(&envelope, "frontier", "math.add")["resume"]["symbol"],
        "math.add"
    );

    let long_name = "a".repeat(MIN_AGENT_CONTEXT_BYTES);
    let long_leaf_name = "b".repeat(MIN_AGENT_CONTEXT_BYTES);
    let minimum_program = parse(
        &format!(
            "module test.agent_minimum; @id(\"ctx.leaf\") fn {long_leaf_name}() -> i64 {{ 0 }} @id(\"ctx.root\") fn {long_name}() -> i64 {{ {long_leaf_name}() }} @id(\"app.main\") fn main() -> i64 {{ 0 }}"
        ),
        Path::new("agent-minimum.spx"),
    )
    .unwrap();
    let minimum = options(
        1,
        MIN_AGENT_CONTEXT_BYTES,
        256,
        &[AgentContextFilter::Ownership],
    );
    let minimum_json = graph::agent_context_json(&minimum_program, "ctx.root", &minimum)
        .unwrap()
        .unwrap();
    assert!(minimum_json.len() <= MIN_AGENT_CONTEXT_BYTES);
    let envelope = document(&minimum_json);
    assert_eq!(envelope["budget"]["used_bytes"], minimum_json.len());
    assert_eq!(envelope["budget"]["used_nodes"], 0);
    let cursor = declaration(&envelope, "frontier", "ctx.root");
    assert_eq!(cursor["kind"], "function");
    assert_eq!(cursor["reasons"], json!(["max_bytes"]));
    assert_eq!(envelope["truncation"]["deferred_known_nodes"], 1);
    assert_eq!(
        envelope["resume_contract"],
        json!({
            "depth": "query.depth", "max_nodes": "query.max_nodes", "filters": "query.filters",
            "max_bytes": "frontier.resume.min_bytes",
        })
    );
    assert_independent_json_parse(&minimum_json);

    let resume_bytes = resume_budget(cursor);
    assert!(resume_bytes > minimum.max_bytes());
    let resumed_options = options(
        minimum.depth(),
        resume_bytes,
        minimum.max_nodes(),
        &[AgentContextFilter::Ownership],
    );
    let resumed = graph::agent_context_json(&minimum_program, "ctx.root", &resumed_options)
        .unwrap()
        .unwrap();
    let envelope = document(&resumed);
    assert_eq!(envelope["budget"]["used_nodes"], 1);
    assert_eq!(
        declaration(&envelope, "facts", "ctx.root")["kind"],
        "function"
    );
    assert_independent_json_parse(&resumed);

    let multi_callee = (MIN_AGENT_CONTEXT_BYTES..=4096)
        .step_by(64)
        .find_map(|max_bytes| {
            let bounded = options(
                1,
                max_bytes,
                8,
                &[
                    AgentContextFilter::Contracts,
                    AgentContextFilter::Ownership,
                    AgentContextFilter::Effects,
                    AgentContextFilter::Types,
                ],
            );
            let json = graph::agent_context_json(&program, "ctx.root", &bounded)
                .ok()
                .flatten()?;
            let envelope = document(&json);
            (envelope["budget"]["used_nodes"] == 1
                && envelope["truncation"]["reasons"] == json!(["depth", "max_bytes"]))
            .then_some(envelope)
        });
    let page = multi_callee.expect("a bounded root-only page must exist");
    assert_eq!(
        declaration(&page, "facts", "ctx.root")["calls"],
        json!(["ctx.left", "ctx.right"])
    );
    for id in ["ctx.left", "ctx.right"] {
        let entry = declaration(&page, "frontier", id);
        assert_eq!(entry["kind"], "function");
        assert_eq!(entry["reasons"], json!(["max_bytes"]));
    }
    assert_eq!(page["truncation"]["omitted_known_nodes"], 3);
    assert_eq!(page["truncation"]["deferred_known_nodes"], 0);
}

#[test]
fn oversized_fact_is_permanently_unavailable_instead_of_a_capped_cursor() {
    let huge_name = "a".repeat(MAX_AGENT_CONTEXT_BYTES);
    let source = format!(
        "module test.agent_oversized; @id(\"ctx.huge\") fn {huge_name}() -> i64 {{ 0 }} @id(\"app.main\") fn main() -> i64 {{ 0 }}"
    );
    let program = parse(&source, Path::new("agent-oversized.spx")).unwrap();
    let maximum = options(
        0,
        MAX_AGENT_CONTEXT_BYTES,
        1,
        &[AgentContextFilter::Effects],
    );
    let diagnostic = graph::agent_context_json(&program, "ctx.huge", &maximum)
        .unwrap_err()
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(diagnostic.code, "SPX-G004");
    assert!(diagnostic.message.contains("permanently unavailable"));
    assert!(diagnostic.message.contains("ctx.huge"));
}

#[test]
fn aggregate_larger_than_contract_maximum_paginates_individually_small_facts() {
    const FACT_COUNT: usize = 24;
    const ID_PADDING: usize = 300_000;

    let padding = "x".repeat(ID_PADDING);
    let ids = (0..FACT_COUNT)
        .map(|index| format!("ctx.aggregate.{index:02}.{padding}"))
        .collect::<Vec<_>>();
    let aggregate_reference_bytes = ids
        .iter()
        .take(FACT_COUNT - 1)
        .map(|id| id.len() * 3)
        .sum::<usize>();
    assert!(aggregate_reference_bytes > MAX_AGENT_CONTEXT_BYTES);
    let mut source =
        String::from("module test.agent_aggregate; @id(\"app.main\") fn main() -> i64 { f0() } ");
    for (index, id) in ids.iter().enumerate() {
        source.push_str(&format!("@id(\"{id}\") fn f{index}() -> i64 {{ "));
        if index + 1 == FACT_COUNT {
            source.push('0');
        } else {
            source.push_str(&format!("f{}()", index + 1));
        }
        source.push_str(" } ");
    }
    let program = parse(&source, Path::new("agent-aggregate.spx")).unwrap();
    let minimum = options(
        FACT_COUNT,
        MIN_AGENT_CONTEXT_BYTES,
        FACT_COUNT + 1,
        &[AgentContextFilter::Effects],
    );
    let first = graph::agent_context_json(&program, "app.main", &minimum)
        .unwrap()
        .unwrap();
    let first = document(&first);
    assert_eq!(first["budget"]["used_nodes"], 0);
    let root_budget = resume_budget(declaration(&first, "frontier", "app.main"));
    assert!(root_budget < MAX_AGENT_CONTEXT_BYTES);
    let root_page = graph::agent_context_json(
        &program,
        "app.main",
        &options(
            FACT_COUNT,
            root_budget,
            FACT_COUNT + 1,
            &[AgentContextFilter::Effects],
        ),
    )
    .unwrap()
    .unwrap();
    let root_page = document(&root_page);
    assert_eq!(
        declaration(&root_page, "facts", "app.main")["kind"],
        "function"
    );
    let next_budget = resume_budget(declaration(&root_page, "frontier", &ids[0]));
    let next_page = graph::agent_context_json(
        &program,
        &ids[0],
        &options(
            FACT_COUNT,
            next_budget,
            FACT_COUNT + 1,
            &[AgentContextFilter::Effects],
        ),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        declaration(&document(&next_page), "facts", &ids[0])["kind"],
        "function"
    );
}

#[test]
fn filters_are_exact_and_unsupported_graph_facets_are_honest() {
    let program = program();
    let filtered = options(
        0,
        8192,
        2,
        &[
            AgentContextFilter::Contracts,
            AgentContextFilter::Effects,
            AgentContextFilter::Diagnostics,
        ],
    );
    let json = graph::agent_context_json(&program, "ctx.root", &filtered)
        .unwrap()
        .unwrap();
    assert!(json.contains("\"contracts\":{"));
    assert!(json.contains("\"effects\":[\"clock.read\"]"));
    assert!(!json.contains("\"ownership\":{"));
    assert!(!json.contains("\"types\":{"));
    assert!(json.contains("\"unavailable\":[\"diagnostics\"]"));
    assert!(json.contains("\"reasons\":[\"depth\",\"unavailable_filters\"]"));
}

#[test]
fn session_protocol_filter_is_envelope_level_declaration_independent_and_opt_in() {
    // Issue #206: `session_protocol` is unlike every other filter here -- its
    // content does not depend on the queried declaration at all (it is the
    // same catalog for `ctx.root` as for `ctx.leaf`), which is exactly the
    // honest constraint this facet documents in its own `"note"` field.
    let program = program();
    let without = options(0, 16 * 1024, 2, &[AgentContextFilter::Effects]);
    let with = options(
        0,
        16 * 1024,
        2,
        &[
            AgentContextFilter::Effects,
            AgentContextFilter::SessionProtocol,
        ],
    );

    let json_without = graph::agent_context_json(&program, "ctx.root", &without)
        .unwrap()
        .unwrap();
    assert!(document(&json_without)
        .get("session_protocol_kernel")
        .is_none());

    let json_with = graph::agent_context_json(&program, "ctx.root", &with)
        .unwrap()
        .unwrap();
    let envelope = document(&json_with);
    assert_eq!(
        envelope["filter_support"]["included"],
        json!(["effects", "session_protocol"])
    );
    let kernel = &envelope["session_protocol_kernel"];
    let specs = kernel["specs"].as_array().unwrap();
    for spec in specs {
        assert_eq!(spec["well_formed"], true, "{spec}");
        assert_eq!(spec["model_checked"], true, "{spec}");
        assert!(spec.get("transitions").is_none(), "{spec}");
    }
    for name in [
        "model-stream-v1",
        "resource-transaction-v1",
        "project-agent-session-v1",
        "database-transaction-v1",
    ] {
        assert_eq!(
            specs.iter().filter(|spec| spec["name"] == name).count(),
            1,
            "{name}"
        );
    }
    let note = kernel["note"].as_str().unwrap();
    assert!(note.contains("not a fact about the queried .spx source"));
    assert!(note.contains("Two real runtime subsystems run on this kernel"));
    assert!(!note.contains("no runtime subsystem calls into"));
    assert_independent_json_parse(&json_with);

    // Determinism: identical query, identical bytes, on two independent calls.
    let replayed = graph::agent_context_json(&program, "ctx.root", &with)
        .unwrap()
        .unwrap();
    assert_eq!(json_with, replayed);

    // Declaration-independence: a wholly different root gets the identical
    // catalog fragment (only the surrounding per-function fact differs).
    let json_leaf = graph::agent_context_json(&program, "ctx.leaf", &with)
        .unwrap()
        .unwrap();
    assert_eq!(*kernel, document(&json_leaf)["session_protocol_kernel"]);
}

#[test]
fn supported_facets_close_nominal_references_without_lifecycle_or_import_edges() {
    let source = r#"
module test.agent_reference_closure;
permit { filesystem.handle.release }
@id("io.file")
resource File { @id("io.file.drop") drop import "io.file.finalize"; }
@id("io.file.host")
interface FileHost permits { filesystem.handle.release } {
    @id("io.file.finalize")
    import fn finalize(file: own File) -> unit
        effects { filesystem.handle.release }
        failure infallible
        consumes file always;
}
@id("file.identity")
fn identity(value: own File) -> File uses { filesystem.handle.release } { value }
@id("app.main")
fn main() -> i64 { 0 }
"#;
    let program = parse(source, Path::new("agent-reference-closure.spx")).unwrap();
    let options = options(
        0,
        16 * 1024,
        4,
        &[AgentContextFilter::Ownership, AgentContextFilter::Types],
    );
    let json = graph::agent_context_json(&program, "file.identity", &options)
        .unwrap()
        .unwrap();
    assert!(json.contains(
        "\"declarations\":[{\"id\":\"io.file\",\"kind\":\"resource\",\"drop_strategy\":\"imported\"}]"
    ));
    assert!(!json.contains("io.file.drop"));
    assert!(!json.contains("io.file.finalize"));
    assert!(!json.contains("\"kind\":\"import\""));
    assert!(!json.contains("\"lifecycle\":"));
    assert!(!json.contains("\"cleanup\":"));
    assert_independent_json_parse(&json);
}

#[test]
fn source_revision_references_and_mutations_are_bound_deterministically() {
    let first = program();
    let whitespace = parse(
        &format!("\n\n{SOURCE}\n"),
        Path::new("agent-context-whitespace.spx"),
    )
    .unwrap();
    let options = options(1, 16 * 1024, 8, &[AgentContextFilter::Types]);
    let first_json = graph::agent_context_json(&first, "ctx.root", &options)
        .unwrap()
        .unwrap();
    let whitespace_json = graph::agent_context_json(&whitespace, "ctx.root", &options)
        .unwrap()
        .unwrap();
    assert_eq!(first_json, whitespace_json);
    let envelope = document(&first_json);
    assert_eq!(envelope["revision"], graph::revision(&first));
    let root = declaration(&envelope, "facts", "ctx.root");
    assert_eq!(root["calls"], json!(["ctx.left", "ctx.right"]));

    let mutated_source = SOURCE.replace("root(40)", "root(41)");
    let mutated = parse(&mutated_source, Path::new("agent-context-mutated.spx")).unwrap();
    assert_ne!(graph::revision(&first), graph::revision(&mutated));
    let mutated_json = graph::agent_context_json(&mutated, "ctx.root", &options)
        .unwrap()
        .unwrap();
    assert_ne!(first_json, mutated_json);
    assert_eq!(
        mutated_json,
        graph::agent_context_json(&mutated, "ctx.root", &options)
            .unwrap()
            .unwrap()
    );
    assert_eq!(
        document(&mutated_json)["revision"],
        graph::revision(&mutated)
    );
}

#[test]
fn option_api_and_cli_reject_unknown_duplicate_and_malformed_inputs() {
    assert_eq!(
        AgentContextOptions::new(
            0,
            MIN_AGENT_CONTEXT_BYTES - 1,
            1,
            [AgentContextFilter::Effects],
        )
        .unwrap_err()
        .code,
        "SPX-G004"
    );
    assert_eq!(
        AgentContextOptions::new(0, MIN_AGENT_CONTEXT_BYTES, 0, [AgentContextFilter::Effects],)
            .unwrap_err()
            .code,
        "SPX-G004"
    );
    assert_eq!(
        AgentContextOptions::new(0, MIN_AGENT_CONTEXT_BYTES, 1, [])
            .unwrap_err()
            .code,
        "SPX-G004"
    );
    assert_eq!(
        AgentContextOptions::new(
            0,
            MIN_AGENT_CONTEXT_BYTES,
            1,
            [AgentContextFilter::Effects, AgentContextFilter::Effects]
        )
        .unwrap_err()
        .code,
        "SPX-G004"
    );

    let fixture = CliFixture::new();
    for arguments in [
        vec!["--unknown", "1"],
        vec!["--depth", "01"],
        vec!["--depth", "nope"],
        vec!["--depth"],
        vec!["--max-nodes", "0"],
        vec!["--max-bytes", "2047"],
        vec!["--filters", "effects,wat"],
        vec!["--filters", "effects,effects"],
        vec!["--depth", "1", "--depth", "2"],
    ] {
        let output = fixture.run(&arguments);
        assert_eq!(output.status.code(), Some(2), "arguments: {arguments:?}");
        assert!(!output.stderr.is_empty(), "arguments: {arguments:?}");
    }

    let success = fixture.run(&[
        "--depth",
        "0",
        "--max-bytes",
        "2048",
        "--max-nodes",
        "1",
        "--filters",
        "effects,targets",
    ]);
    assert!(success.status.success());
    let stdout = String::from_utf8(success.stdout).unwrap();
    let payload = stdout.strip_suffix('\n').expect("CLI line terminator");
    let envelope = document(payload);
    assert_eq!(envelope["schema"], "semaprax.agent-context.v1");
    assert_eq!(
        envelope["filter_support"]["unavailable"],
        json!(["targets"])
    );
    assert!(payload.len() <= 2048);
}

fn declaration<'a>(page: &'a Value, section: &str, id: &str) -> &'a Value {
    page[section]
        .as_array()
        .expect("declaration array")
        .iter()
        .find(|entry| entry["id"] == id)
        .unwrap_or_else(|| panic!("missing {id} in {section}"))
}

fn resume_budget(cursor: &Value) -> usize {
    cursor["resume"]["min_bytes"]
        .as_u64()
        .unwrap()
        .try_into()
        .unwrap()
}

fn assert_independent_json_parse(json: &str) {
    let output = Command::new("node")
        .arg("-e")
        .arg("JSON.parse(process.argv[1]);")
        .arg(json)
        .output()
        .expect("Node.js is required for the independent agent-context JSON gate");
    assert!(
        output.status.success(),
        "independent JSON parse failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

struct CliFixture(TempDir);

impl CliFixture {
    fn new() -> Self {
        let directory = TempDir::new("agent-context-cli");
        fs::write(directory.join("context.spx"), SOURCE).unwrap();
        Self(directory)
    }

    fn run(&self, options: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg("context")
            .arg(self.0.join("context.spx"))
            .arg("ctx.root")
            .args(options)
            .output()
            .unwrap()
    }
}
