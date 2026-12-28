//! Exercise the real CLI and reverse the positional wire without its renderer.
#[path = "../support/temp_dir.rs"]
mod temp_dir;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use temp_dir::TempDir;

fn query(path: &Path, target: &str, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("context")
        .arg(path)
        .arg(target)
        .args(options)
        .output()
        .unwrap()
}

fn success(output: Output) -> String {
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    let mut wire = String::from_utf8(output.stdout).unwrap();
    assert_eq!(wire.pop(), Some('\n'));
    assert!(!wire.contains('\n'));
    wire
}

fn endpoint(nodes: &[Value], reference: &Value) -> (Value, Value) {
    let index = reference.as_u64().map(|n| usize::try_from(n).unwrap());
    let (id, path) = match index {
        Some(i) => (&nodes[i][0], &nodes[i][3]),
        None => {
            assert_eq!(reference.as_array().unwrap().len(), 2);
            (&reference[0], &reference[1])
        }
    };
    assert_eq!(
        index,
        nodes
            .iter()
            .position(|row| row[0] == *id && row[3] == *path)
    );
    (id.clone(), path.clone())
}

fn compare(plain: &str, indexed: &str) -> usize {
    let value: Value = serde_json::from_str(indexed).unwrap();
    assert_eq!(value["schema"], "semaprax.project-agent-context.v2");
    assert_eq!(value["authority"], false);
    let nodes = value["nodes"].as_array().unwrap();
    let edges: Vec<_> = value["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            assert_eq!(row.as_array().unwrap().len(), 5);
            let (caller, from) = endpoint(nodes, &row[1]);
            let (target, to) = endpoint(nodes, &row[2]);
            json!([row[0], caller, target, from, to, row[3], row[4]])
        })
        .collect();
    assert!(!edges.is_empty());
    assert_eq!(value["budget"][1], edges.len());
    // Replacing only the schema and edge values also pins field order,
    // revision digests, truncation, frontier and every other envelope byte.
    let restored = indexed
        .replacen("project-agent-context.v2", "project-agent-context.v1", 1)
        .replacen(
            &format!("\"edges\":{}", value["edges"]),
            &format!("\"edges\":{}", json!(edges)),
            1,
        );
    assert_eq!(
        serde_json::from_str::<Value>(&restored).unwrap(),
        serde_json::from_str::<Value>(plain).unwrap()
    );
    assert_eq!(restored, plain);
    edges.len()
}

#[test]
fn indexed_calculator_directory_and_manifest_reconstruct_v1() {
    let project = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    let mut args = vec![
        "--direction",
        "both",
        "--depth",
        "1",
        "--max-bytes",
        "2048",
        "--max-nodes",
        "16",
    ];
    let plain = success(query(&project, "calculator.add", &args));
    args.insert(2, "--indexed");
    let indexed = success(query(&project, "calculator.add", &args));
    compare(&plain, &indexed);
    args.remove(2);
    args.push("--indexed");
    assert_eq!(
        indexed,
        success(query(
            &project.join("semaprax.toml"),
            "calculator.add",
            &args
        ))
    );
}

// Local edges are unique per caller/target. Keep the helper and path shared,
// with a distinct real site and expression in each caller.
fn clients(count: usize) -> TempDir {
    let root = TempDir::new("context-indexed");
    let app = "src/agent_context/repeated_calls/shared_arithmetic_operations_for_multiple_clients/app.spx";
    fs::create_dir_all(root.join(app).parent().unwrap()).unwrap();
    let manifest = format!(
        r#"schema = "semaprax.project.v1"
name = "clients"
entry = "clients.app"
sources = ["{app}", "tests.spx"]
web_exports = ["clients.add"]
tests = ["clients.tests"]
"#
    );
    fs::write(root.join("semaprax.toml"), manifest).unwrap();
    let write = |path: &str, source: &str| {
        let program = semaprax::parse(source, path).unwrap();
        fs::write(root.join(path), semaprax::format::canonical(&program)).unwrap();
    };
    write(
        "tests.spx",
        "module clients.tests;\n@id(\"clients.tests.main\") fn main() -> i64 { 0 }\n",
    );
    let mut source = String::from(
        "module clients.app;\n@id(\"clients.add\") fn add(left: i64, right: i64) -> i64 { left + right }\n",
    );
    for i in 0..count {
        source.push_str(&format!(
            "@id(\"clients.f{i}\") fn f{i}() -> i64 {{ add(40, 2) }}\n"
        ));
    }
    source.push_str("@id(\"clients.main\") fn main() -> i64 { 0 }\n");
    write(app, &source);
    root
}

fn reverse(root: &Path, indexed: bool, limit: usize) -> Output {
    let bytes = limit.to_string();
    let mut args = vec![
        "--direction",
        "reverse",
        "--depth",
        "1",
        "--max-bytes",
        &bytes,
        "--max-nodes",
        "32",
    ];
    if indexed {
        args.insert(0, "--indexed");
    }
    query(root, "clients.add", &args)
}

fn over(output: Output, required: usize, limit: usize) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    let err = String::from_utf8(output.stderr).unwrap();
    assert!(
        err.contains("SPX-G004")
            && err.contains(&format!(
                "requires {required} output bytes but max_bytes is {limit}"
            )),
        "{err}"
    );
}

#[test]
fn indexed_shared_helper_fits_minimum_and_charges_the_exact_wire_before_newline() {
    for callers in [4, 18] {
        let project = clients(callers);
        let plain = success(reverse(&project, false, 9999));
        let indexed = success(reverse(&project, true, 9999));
        assert_eq!(compare(&plain, &indexed), callers);
        assert!(indexed.len() < plain.len());
        // All limits here are four digits. Only query[2] changes.
        let limit = if callers == 4 { 2048 } else { indexed.len() };
        assert!((2048..9999).contains(&limit));
        let exact = success(reverse(&project, true, limit));
        assert_eq!(exact, indexed.replacen(",9999,", &format!(",{limit},"), 1));
        if callers == 4 {
            assert!(exact.len() <= 2048 && plain.len() > 2048);
            over(reverse(&project, false, 2048), plain.len(), 2048);
            let mut args = vec![
                "--direction",
                "reverse",
                "--depth",
                "1",
                "--max-nodes",
                "3",
                "--max-bytes",
                "9999",
            ];
            let cut = success(query(&project, "clients.add", &args));
            args.push("--indexed");
            let refs = success(query(&project, "clients.add", &args));
            assert_eq!(compare(&cut, &refs), 2);
            let value: Value = serde_json::from_str(&refs).unwrap();
            assert_eq!(value["truncation"]["truncated"], true);
            assert!(!value["frontier"].as_array().unwrap().is_empty());
        } else {
            assert_eq!(exact.len(), limit);
            over(reverse(&project, true, limit - 1), limit, limit - 1);
        }
    }
}

#[test]
fn indexed_rejects_duplicate_file_rust_modes_filters_and_unknown_options() {
    let project = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    let file = project.join("src/core.spx");
    let root = TempDir::new("context-indexed-rust");
    let rust = root.join("selected.spx");
    fs::write(
        &rust,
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
    for (path, target, args) in [
        (
            &project,
            "calculator.add",
            vec!["--indexed", "--depth", "1", "--indexed"],
        ),
        (
            &project,
            "calculator.add",
            vec!["--indexed", "--filters", "contracts"],
        ),
        (
            &project,
            "calculator.add",
            vec!["--indexed", "--direction", "sideways"],
        ),
        (&project, "calculator.add", vec!["--indexed", "v2"]),
        (&file, "calculator.add", vec!["--indexed"]),
        (&rust, "rust.host.is_match", vec!["--indexed"]),
        (
            &rust,
            "rust.host.is_match",
            vec!["--rust-index", "missing-index.json", "--indexed"],
        ),
        (
            &rust,
            "regex::",
            vec![
                "--indexed",
                "--rust-index",
                "missing-index.json",
                "--candidates",
            ],
        ),
    ] {
        let output = query(path, target, &args);
        assert_eq!(output.status.code(), Some(2), "{args:?} {output:?}");
        assert!(output.stdout.is_empty() && !output.stderr.is_empty());
    }
}
