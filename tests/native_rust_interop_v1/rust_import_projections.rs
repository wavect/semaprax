use super::*;
use semaprax::{impact, review};
use std::fs;
use std::path::PathBuf;

struct SourceCase {
    directory: temp_dir::TempDir,
    source: PathBuf,
    patch: PathBuf,
}

impl SourceCase {
    fn new(source: &str) -> Self {
        let directory = temp_dir::TempDir::new("rust-projections");
        let source_path = directory.join("source.spx");
        let patch = directory.join("change.spatch");
        fs::write(&source_path, source).unwrap();
        let revision = graph::revision(&parse(source, &source_path).unwrap());
        fs::write(
            &patch,
            format!("base {revision}\nrename rust.host.helper to renamed_helper\n"),
        )
        .unwrap();
        Self {
            directory,
            source: source_path,
            patch,
        }
    }
}

#[test]
fn native_rust_imports_remain_closed_in_generic_context_impact_and_review() {
    for source in [
        r#"module test.rust_projection;
@id("rust.host") interface RustHost permits {  } {
    @id("rust.host.selected") import rust fn selected(value: i64) -> i64 effects {  } failure infallible;
}
@id("rust.host.main") fn main() -> i64 { 0 }
@id("rust.host.helper") fn helper() -> i64 { 1 }
"#,
        r#"module test.rust_projection;
@id("rust.host") interface RustHost permits {  } {
    @id("rust.host.selected") import rust selected fn selected from "local_api_fixture::cfg_selected" effects {  } failure infallible;
}
@id("rust.host.main") fn main() -> i64 { 0 }
@id("rust.host.helper") fn helper() -> i64 { 1 }
"#,
    ] {
        let case = SourceCase::new(source);
        let program = parse(source, &case.source).unwrap();
        let context = graph::context_json(&program, "rust.host.main", 1).unwrap_err();
        assert!(matches!(context[0].code, "SPX-G218" | "SPX-B147"));
        let before = fs::read(&case.source).unwrap();
        let impact = impact::preview(
            &case.source,
            &case.patch,
            &impact::SemanticImpactOptions::default(),
        )
        .unwrap_err();
        assert!(
            matches!(impact[0].code, "SPX-G218" | "SPX-B147"),
            "{impact:?}"
        );
        let review = review::preview(&case.source, &case.patch).unwrap_err();
        assert!(matches!(review[0].code, "SPX-G218" | "SPX-B147"));
        assert_eq!(fs::read(&case.source).unwrap(), before);
        case.directory.close().unwrap();
    }
}

const MIXED: &str = include_str!("../../examples/calculator-rust/functions/math.spx");

fn callback_cli(source: &Path, id: &str, options: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("context")
        .arg(source)
        .arg(id)
        .args(options)
        .env_remove("RUSTC")
        .env_remove("CLANG")
        .env_remove("SEMAPRAX_ARCHIVER")
        .env("PATH", "")
        .output()
        .unwrap()
}

#[test]
fn callback_context_matches_checked_graph_and_keeps_generic_refusals() {
    let dir = temp_dir::TempDir::new("rust-callback-context");
    let path = dir.join("callbacks.spx");
    let program = parse(MIXED, &path).unwrap();
    let canonical = format::canonical(&program);
    fs::write(&path, &canonical).unwrap();
    let parsed = parse(&canonical, &path).unwrap();
    assert_eq!(format::canonical(&parsed), canonical);
    let module: serde_json::Value =
        serde_json::from_str(&graph::to_json(&program).unwrap()).unwrap();
    for id in ["host.adjust", "host.double"] {
        let run = callback_cli(&path, id, &["--max-bytes", "2048"]);
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(run.stderr.is_empty());
        let bytes = run.stdout.strip_suffix(b"\n").unwrap();
        let data: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(data["schema"], "semaprax.native-rust-callback-context.v1");
        assert_eq!(data["revision"], module["revision"]);
        assert_eq!(data["module"], "calculator.functions");
        assert_eq!(data["import_id"], id);
        let import = module["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == id)
            .unwrap();
        assert_eq!(data["interface_id"], import["owner"]);
        for key in [
            "name",
            "parameters",
            "effects",
            "required_authority",
            "failure",
        ] {
            assert_eq!(data[key], import[key], "{key}");
        }
        for key in ["type", "ownership_mode"] {
            assert_eq!(data["result"][key], import["result"][key], "{key}");
        }
        assert_eq!(data["callers"], serde_json::json!(["calculator.apply"]));
        assert_eq!(data["caller_count"], 1);
        assert_eq!(data["truncated"], false);
        assert_eq!(data["budget"]["used_bytes"], bytes.len());
        assert_eq!(data["budget"]["max_bytes"], 2048);
        assert!(bytes.len() <= 2048);
        let library =
            semaprax::rust_api_context::native_rust_callback_context_json(&parsed, id, 2048)
                .unwrap()
                .unwrap();
        assert_eq!(bytes, library.as_bytes());
        assert_eq!(
            graph::context_json(&parsed, id, 1).unwrap_err()[0].code,
            "SPX-G218"
        );
    }
    for id in ["twice", "calculator.apply"] {
        let run = callback_cli(&path, id, &[]);
        assert!(run.stdout.is_empty());
        assert_eq!(run.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&run.stderr).contains("SPX-G218"));
    }
    let run = callback_cli(&path, "host.double", &["--depth", "1"]);
    assert_eq!(run.status.code(), Some(2));
    assert!(run.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&run.stderr).contains("does not accept graph traversal options")
    );
    // An error in another function must still reject the whole input.
    fs::write(&path, MIXED.replace("    0\n", "    true\n")).unwrap();
    let run = callback_cli(&path, "host.double", &[]);
    assert_eq!(run.status.code(), Some(1));
    assert!(run.stdout.is_empty());
    assert!(String::from_utf8_lossy(&run.stderr).contains("error[SPX-"));
    dir.close().unwrap();
}

#[test]
fn callback_context_has_a_stable_unique_bounded_caller_prefix() {
    use semaprax::rust_api_context::native_rust_callback_context_json as context;
    let path = Path::new("bounded.spx");
    let mut source = MIXED.to_owned();
    for i in (0..72).rev() {
        source.push_str(&format!(
            "\n@id(\"calculator.direct.{i:03}\")\nfn extra_{i}(n: i64) -> i64 uses {{ host.math }} {{ twice(twice(n)) }}\n"
        ));
    }
    let program = parse(&source, path).unwrap();
    let expected = std::iter::once("calculator.apply".to_owned())
        .chain((0..72).map(|i| format!("calculator.direct.{i:03}")))
        .collect::<Vec<_>>();
    for limit in [2048, 4096, 65536] {
        let json = context(&program, "host.double", limit).unwrap().unwrap();
        let data: serde_json::Value = serde_json::from_str(&json).unwrap();
        let count = data["callers"].as_array().unwrap().len();
        assert!(count > 0 && json.len() <= limit.min(4096));
        assert_eq!(data["budget"]["used_bytes"], json.len());
        assert_eq!(data["budget"]["max_bytes"], limit.min(4096));
        assert_eq!(data["caller_count"], expected.len());
        assert_eq!(data["callers"], serde_json::json!(&expected[..count]));
        assert_eq!(data["truncated"], limit == 2048);
        assert_eq!(count == expected.len(), limit != 2048);
    }
    assert_eq!(
        context(&program, "host.double", 1).unwrap_err()[0].code,
        "SPX-G004"
    );
    let indexed = parse(OPAQUE_OWNER_SOURCE, path).unwrap();
    assert!(context(&indexed, "owner.new", 2048).unwrap().is_none());
}
