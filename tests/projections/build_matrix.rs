//! Cross-check the manifest family gate against actual public CLI routes.
use crate::calculator_project::calculator;
use serde_json::Value;
use std::path::Path;
use std::process::Command;

const TABLES: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "calculator"
version = "0.1.0"

[modules]
entry = "calculator.app"
sources = ["src/app.spx", "src/core.spx", "src/tests.spx"]
tests = ["calculator.tests"]

[exports]
web = ["calculator.add", "calculator.divide", "calculator.is-negative", "calculator.multiply", "calculator.not", "calculator.subtract"]
"#;

fn restrict(root: &Path, matrix: &str) {
    std::fs::write(
        root.join("semaprax.toml"),
        format!("{TABLES}\n[targets]\nmatrix = [{matrix}]\n"),
    )
    .unwrap();
}

fn invoke(root: &Path, args: &[&str], status: i32) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(status), "{args:?} {result:?}");
    assert!(result.stderr.is_empty(), "{result:?}");
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn oci_carries_wasm_and_refusal_precedes_output_effects() {
    use semaprax::project::ProjectManifest;
    assert_eq!(
        ProjectManifest::build_target_family("rust"),
        Some("native64")
    );
    assert_eq!(ProjectManifest::build_target_family("other"), None);
    let root = calculator("oci-matrix");
    for (matrix, target) in [(r#""native64""#, "oci"), (r#""wasm32""#, "native")] {
        restrict(&root, matrix);
        let refusal = invoke(
            &root,
            &[
                "build",
                ".",
                "--target",
                target,
                "-o",
                "absent/out",
                "--json",
            ],
            1,
        );
        assert_eq!(refusal["code"], "SPX-J122");
        assert!(!root.join("absent").exists());
    }
    let built = invoke(
        &root,
        &["build", ".", "--target", "oci", "-o", "layout", "--json"],
        0,
    );
    assert_eq!(built["target"], "oci");
    assert!(root.join("layout/oci-layout").is_file());
    let blobs = std::fs::read_dir(root.join("layout/blobs/sha256")).unwrap();
    assert!(blobs
        .map(|entry| std::fs::read(entry.unwrap().path()).unwrap())
        .any(|bytes| bytes.starts_with(b"\0asm")));
}

#[test]
fn targets_follow_checked_revisions_and_matrix_without_building() {
    let root = calculator("target-catalog");
    let list = ["check", ".", "--targets"];
    let initial = invoke(&root, &list, 0);
    assert_eq!(initial["scope"], "manifest_only");
    assert!(initial["matrix"].is_null());
    assert_eq!(initial["targets"].as_object().unwrap().len(), 5);
    assert_eq!(
        initial["targets"]["native"],
        serde_json::json!(["native64", null])
    );
    assert_eq!(initial["default"], "web");
    assert_eq!(
        initial,
        invoke(&root, &["check", "semaprax.toml", "--targets"], 0)
    );
    restrict(&root, r#""native64""#);
    let manifest = std::fs::read(root.join("semaprax.toml")).unwrap();
    let result = invoke(&root, &list, 0);
    assert_ne!(initial["revision"], result["revision"]);
    assert_eq!(
        result["revision"],
        invoke(&root, &["check", ".", "--json"], 0)["revision"]
    );
    for name in ["web", "wasm", "npm", "oci"] {
        let focused = invoke(&root, &["check", ".", "--targets", "--target", name], 1);
        assert_eq!(focused["targets"].as_object().unwrap().len(), 1);
        assert_eq!(focused["revision"], result["revision"]);
        assert_eq!(focused["targets"][name], result["targets"][name]);
        assert_eq!(
            result["targets"][name],
            serde_json::json!(["wasm32", "SPX-J122"])
        );
    }
    assert_eq!(std::fs::read(root.join("semaprax.toml")).unwrap(), manifest);
    assert!(!root.join("calculator-web").exists());
    let file = root.join("src/app.spx");
    let old = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("// new revision\n{old}")).unwrap();
    assert_ne!(invoke(&root, &list, 0)["revision"], result["revision"]);
    std::fs::write(&file, "module bad; π").unwrap();
    let failure = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(&*root)
        .args(list)
        .output()
        .unwrap();
    assert_eq!(failure.status.code(), Some(1));
    let out = String::from_utf8(failure.stdout).unwrap();
    assert!(out.contains("SPX-") && !out.contains("semaprax.project-targets.v1"));
}

/// `ask` is behind the recursive `cycle` on both branches, `other` behind one.
/// The vector helper selects the joined linker. A scalar-only Project
/// checks its Web exports before emission and rejects `yield` at check time.
/// Nothing reaches `stray`. A Web build starts from `work`, a native one from
/// `main`.
const BLOCKED: &str = r#"module calculator.app;

@id("app.size") fn size(v: borrow Vec<i64>) -> usize { vec_len<i64>(v) }
@id("app.ask") fn ask(seed: i64) -> i64 yields i64 -> i64 { let answer = yield seed; answer }
@id("app.other") fn other(seed: i64) -> i64 yields i64 -> i64 { let answer = yield seed; answer }
@id("app.stray") fn stray(seed: i64) -> i64 yields i64 -> i64 { let answer = yield seed; answer }
@id("app.cycle") fn cycle(n: i64) -> i64 { if n == 0 { ask(0) } else { cycle(n - 1) } }
@id("app.left") fn left(n: i64) -> i64 { cycle(n) }
@id("app.right") fn right(n: i64) -> i64 { cycle(n) + other(n) }
@id("app.work") fn work(n: i64) -> i64 { left(n) + right(n) }
@id("app.main") fn main() -> i64 { left(1) + right(1) }
"#;

fn names(root: &Path) -> Vec<std::ffi::OsString> {
    let entries = std::fs::read_dir(root).unwrap();
    let mut names = entries
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[test]
fn explained_blockers_match_real_builds_before_and_after_their_calls_go() {
    let root = calculator("target-explanation");
    let manifest = TABLES.replace(
        r#"["calculator.add", "calculator.divide", "calculator.is-negative", "calculator.multiply", "calculator.not", "calculator.subtract"]"#,
        r#"["app.work"]"#,
    );
    std::fs::write(root.join("semaprax.toml"), &manifest).unwrap();
    let app = root.join("src/app.spx");
    let write = |source: &str| {
        let program = semaprax::parse(source, "app.spx").unwrap();
        std::fs::write(&app, semaprax::format::canonical(&program)).unwrap();
    };
    let explain = |target, status| {
        let args = ["check", ".", "--targets", "--target", target, "--explain"];
        invoke(&root, &args, status)
    };
    let build = |target, output, status| {
        let args = ["build", ".", "--target", target, "-o", output, "--json"];
        invoke(&root, &args, status)
    };

    write(BLOCKED);
    let before = names(&root);
    let revision = invoke(&root, &["check", ".", "--json"], 0)["revision"].clone();
    for (target, entry) in [("native", "app.main"), ("web", "app.work")] {
        let report = explain(target, 1);
        assert_eq!(report["revision"], revision);
        assert_eq!(report["entry"], entry);
        assert_eq!(report["decision"], "blocked");
        assert_eq!(report["manifest"]["admitted"], true);
        assert_eq!(report["external_tools"]["status"], "unobserved");
        let source = &report["source"];
        assert_eq!(source["routes_complete"], true);
        assert_eq!(
            source["detach"],
            serde_json::json!([["app.cycle", "app.ask"], ["app.right", "app.other"]])
        );
        // Every route, spelled out from the shared segments.
        let segments = source["segments"].as_array().unwrap();
        let spelled = |end: &Value| {
            let mut path = Vec::new();
            let mut step = end.as_u64();
            while let Some(at) = step {
                let segment = &segments[at as usize];
                path.insert(0, segment[1].as_str().unwrap().to_owned());
                step = segment[0].as_u64();
            }
            path.join(" ")
        };
        let rows = source["blockers"].as_array().unwrap();
        let routes = |id: &str| {
            let row = rows.iter().find(|row| row["id"] == id).unwrap();
            assert_eq!(row["location"]["file"], "src/app.spx");
            let ends = row["routes"].as_array().unwrap();
            ends.iter().map(spelled).collect::<Vec<_>>()
        };
        assert_eq!(
            routes("app.ask"),
            [
                format!("{entry} app.left app.cycle app.ask"),
                format!("{entry} app.right app.cycle app.ask"),
            ]
        );
        assert_eq!(
            routes("app.other"),
            [format!("{entry} app.right app.other")]
        );
        let refusal = build(target, "refused", 1);
        assert!(rows.iter().any(|row| row["code"] == refusal["code"]));
        assert_eq!(explain(target, 1), report);
    }
    assert_eq!(names(&root), before);

    // Without one of the two calls the build is still blocked.
    write(&BLOCKED.replace("ask(0)", "0"));
    for target in ["native", "web"] {
        let report = explain(target, 1);
        assert_eq!(
            report["source"]["detach"],
            serde_json::json!([["app.right", "app.other"]])
        );
        build(target, "refused", 1);
    }
    write(
        &BLOCKED
            .replace("ask(0)", "0")
            .replace(" + other(n)", " + n"),
    );
    for target in ["native", "web"] {
        let report = explain(target, 0);
        assert_eq!(report["decision"], "admitted");
        assert_ne!(report["revision"], revision);
        assert_eq!(report["host"]["imports"].is_array(), target == "web");
        assert_eq!(names(&root), before);
    }
    for (target, output) in [("native", "program"), ("web", "package")] {
        build(target, output, 0);
    }

    // The matrix and the source are separate answers.
    let restricted = format!("{manifest}\n[targets]\nmatrix = [\"native64\"]\n");
    std::fs::write(root.join("semaprax.toml"), restricted).unwrap();
    let report = explain("web", 1);
    assert_eq!(report["manifest"]["code"], "SPX-J122");
    assert_eq!(report["source"]["admitted"], true);
}

/// A Web export beside a Copy record takes no function value, and a native
/// program does. The vector helper selects the joined linker.
const CLOSURE: &str = r#"module calculator.app;

@id("app.size") fn size(v: borrow Vec<i64>) -> usize { vec_len<i64>(v) }
@id("app.Pair") record Pair { @id("app.Pair.left") left: i64, }
@id("app.apply") fn apply(op: fn(i64) -> i64, n: i64) -> i64 { op(n) }
@id("app.make") fn make(seed: i64) -> i64 {
    let pair = Pair { left: seed };
    apply(fn(v: i64) -> i64 { v + seed }, pair.left)
}
@id("app.left") fn left(n: i64) -> i64 { make(n) }
@id("app.right") fn right(n: i64) -> i64 { make(n) + 1 }
@id("app.work") fn work(n: i64) -> i64 { left(n) + right(n) }
@id("app.main") fn main() -> i64 { work(1) }
"#;

#[test]
fn an_explained_closure_names_its_source_parent_and_paths() {
    let root = calculator("target-closure");
    let (head, _) = TABLES.split_once("web = ").unwrap();
    std::fs::write(
        root.join("semaprax.toml"),
        format!("{head}web = [\"app.work\"]\n"),
    )
    .unwrap();
    let program = semaprax::parse(CLOSURE, "app.spx").unwrap();
    let app = semaprax::format::canonical(&program);
    std::fs::write(root.join("src/app.spx"), &app).unwrap();
    let before = names(&root);
    let explain = |target, status| {
        let args = ["check", ".", "--targets", "--target", target, "--explain"];
        invoke(&root, &args, status)
    };
    assert_eq!(explain("native", 0)["decision"], "admitted");

    let report = explain("web", 1);
    let checked = invoke(&root, &["check", ".", "--json"], 0);
    assert_eq!(report["revision"], checked["revision"]);
    let rows = report["source"]["blockers"].as_array().unwrap();
    let row = rows.iter().find(|row| row["id"] == "app.make").unwrap();
    assert_eq!(row["routes"].as_array().unwrap().len(), 2);
    let closure = &row["closure"];
    assert_eq!(closure["parent"], "app.make");
    assert_eq!(closure["refused"], "construction");
    assert_eq!(closure["created"], row["location"]);
    assert_eq!(closure["created"]["file"], "src/app.spx");
    let start = closure["created"]["start"].as_u64().unwrap() as usize;
    assert!(app[start..].starts_with("fn(v: i64)"));
    assert_eq!(
        closure["construction"],
        serde_json::json!(["app.work", "app.left", "app.make"])
    );
    assert_eq!(
        closure["application"],
        serde_json::json!([
            "app.work",
            "app.left",
            "app.make",
            "app.apply",
            closure["id"]
        ])
    );
    println!(
        "closure refusal bytes: source {}, report {}, row {}",
        app.len(),
        report.to_string().len(),
        row.to_string().len()
    );
    assert_eq!(explain("web", 1), report);

    let args = ["build", ".", "--target", "web", "-o", "refused", "--json"];
    let refusal = invoke(&root, &args, 1);
    assert!(rows.iter().any(|row| row["code"] == refusal["code"]));
    assert_eq!(names(&root), before);
}

#[test]
fn target_usage_cannot_select_a_private_target_or_source() {
    let root = calculator("target-usage");
    for args in [
        vec!["check", "src/app.spx", "--targets"],
        vec!["check", ".", "--targets", "--json"],
        vec!["check", ".", "--targets", "--target"],
        vec!["check", ".", "--targets", "--target", "unknown\noption"],
        vec!["check", ".", "--targets", "--target", "rust"],
        vec!["check", ".", "--targets", "--explain"],
        vec!["check", ".", "--targets", "--target", "oci", "--explain"],
        vec![
            "check",
            ".",
            "--targets",
            "--target",
            "web",
            "--explain",
            "--max-bytes",
            "0",
        ],
        vec![
            "check",
            ".",
            "--targets",
            "--target",
            "native",
            "--target",
            "web",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(&*root)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8(output.stderr)
            .unwrap()
            .contains("unknown\noption"));
    }
}
