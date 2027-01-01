//! Actual CLI selector routing; no compiler build or target runtime is invoked.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
#[path = "support/temp_dir.rs"]
mod temp_dir;

const VALID: &str = "module route.valid; @id(\"route.main\") fn main() -> i64 { 42 }\n";
const INVALID: &str = "not a module\n";

fn fixture() -> PathBuf {
    let path = temp_dir::reserve_in(&std::env::temp_dir(), "check-routing");
    eprintln!("retained CLI check fixture: {}", path.display());
    path
}

fn cli(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("check")
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap()
}

fn same_result(first: &Output, second: &Output) {
    assert_eq!(first.status.code(), second.status.code());
    assert_eq!(first.stdout, second.stdout);
    assert_eq!(first.stderr, second.stderr);
}

#[test]
fn source_json_flag_order_cannot_select_a_shadow_file() {
    let root = fixture();
    fs::write(root.join("valid.spx"), VALID).unwrap();
    fs::write(root.join("invalid.spx"), INVALID).unwrap();
    fs::write(root.join("--json"), INVALID).unwrap();
    let before = cli(&root, &["--json", "valid.spx"]);
    let after = cli(&root, &["valid.spx", "--json"]);
    same_result(&before, &after);
    assert!(before.status.success());
    assert!(before.stderr.is_empty());
    let verified: serde_json::Value = serde_json::from_slice(&before.stdout).unwrap();
    assert_eq!(verified["status"], "verified");
    assert_eq!(verified["path"], "valid.spx");
    assert!(verified["revision"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert_eq!(fs::read_to_string(root.join("--json")).unwrap(), INVALID);

    // A valid shadow would make the old argument-reparsing route report
    // success for this invalid requested source. The parsed path must win.
    fs::write(root.join("--json"), VALID).unwrap();
    let before = cli(&root, &["--json", "invalid.spx"]);
    let after = cli(&root, &["invalid.spx", "--json"]);
    same_result(&before, &after);
    assert_eq!(before.status.code(), Some(1));
    assert!(before.stderr.is_empty());
    let diagnostic: serde_json::Value = serde_json::from_slice(&before.stdout).unwrap();
    assert_eq!(diagnostic["code"], "SPX-P104");
    assert!(String::from_utf8(before.stdout)
        .unwrap()
        .contains("invalid.spx"));
    let human = cli(&root, &["invalid.spx"]);
    assert_eq!(human.status.code(), Some(1));
    assert!(human.stdout.is_empty());
    let human_stderr = String::from_utf8_lossy(&human.stderr);
    assert!(human_stderr.contains(" at invalid.spx:1:1"));
    assert!(!human_stderr.contains("--help"));
    assert_eq!(fs::read_to_string(root.join("--json")).unwrap(), VALID);
    assert_eq!(fs::read_to_string(root.join("valid.spx")).unwrap(), VALID);
    assert_eq!(
        fs::read_to_string(root.join("invalid.spx")).unwrap(),
        INVALID
    );
    let plain = cli(&root, &["valid.spx"]);
    assert!(plain.status.success() && plain.stderr.is_empty());
    assert!(String::from_utf8(plain.stdout)
        .unwrap()
        .starts_with("verified valid.spx (sha256:"));
}

#[test]
fn project_default_and_explicit_selectors_keep_the_same_result() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    let plain = cli(&root, &[]);
    assert!(plain.status.success());
    for arguments in [
        &["semaprax.toml"][..],
        &["--manifest-path", "semaprax.toml"][..],
    ] {
        same_result(&plain, &cli(&root, arguments));
    }
    let json = cli(&root, &["--json"]);
    assert!(json.status.success() && json.stderr.is_empty());
    let envelope: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(envelope["status"], "verified");
    assert_eq!(envelope["name"], "calculator");
    assert!(envelope["revision"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    for arguments in [
        &["--json", "semaprax.toml"][..],
        &["semaprax.toml", "--json"][..],
        &["--json", "--manifest-path", "semaprax.toml"][..],
        &["--manifest-path", "semaprax.toml", "--json"][..],
    ] {
        same_result(&json, &cli(&root, arguments));
    }
}

#[test]
fn directory_without_a_manifest_reports_the_missing_manifest() {
    let root = fixture();
    fs::create_dir(root.join("empty")).unwrap();
    let human = cli(&root, &["empty"]);
    assert_eq!(human.status.code(), Some(1));
    assert!(human.stdout.is_empty());
    let stderr = String::from_utf8(human.stderr).unwrap();
    assert!(
        stderr.starts_with("error[SPX-J102]: cannot inspect declared Project v1 manifest "),
        "{stderr}"
    );
    assert!(stderr.contains("semaprax.toml"), "{stderr}");
    assert!(!stderr.contains("Is a directory"), "{stderr}");

    let json = cli(&root, &["empty", "--json"]);
    assert_eq!(json.status.code(), Some(1));
    assert!(json.stderr.is_empty());
    let diagnostic: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(diagnostic["code"], "SPX-J102");
    assert_eq!(fs::read_dir(root.join("empty")).unwrap().count(), 0);
}

#[test]
fn no_input_outside_a_project_names_the_admitted_inputs() {
    let root = fixture();
    const HELP: &str = "help: no `semaprax.toml` in the current directory: pass a `.spx` file, a project directory, or run from inside a project";
    for arguments in [&[][..], &["semaprax.toml"][..]] {
        let output = cli(&root, arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.starts_with("error[SPX-J102]: "), "{stderr}");
        assert!(stderr.contains(HELP), "{arguments:?}: {stderr}");
    }
    let json = cli(&root, &["--json"]);
    assert_eq!(json.status.code(), Some(1));
    let diagnostic: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(diagnostic["code"], "SPX-J102");
    assert!(diagnostic["help"]
        .as_str()
        .unwrap()
        .starts_with("no `semaprax.toml`"));
    // An explicitly named manifest is the caller's: no hint.
    let explicit = cli(&root, &["--manifest-path", "elsewhere/semaprax.toml"]);
    assert_eq!(explicit.status.code(), Some(1));
    assert!(!String::from_utf8(explicit.stderr)
        .unwrap()
        .contains("help:"));
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}

#[test]
fn malformed_selectors_reject_before_attempting_source_io() {
    let root = fixture();
    for arguments in [
        &["--json", "--json", "missing.spx"][..],
        &["missing.spx", "--unknown"][..],
        &["missing.spx", "--manifest-path", "semaprax.toml"][..],
        &["missing.spx", "second.spx"][..],
    ] {
        let output = cli(&root, arguments);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8(output.stderr)
            .unwrap()
            .contains("SPX-I001"));
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    }
}

#[test]
fn source_check_includes_hir_and_cleanup_validation() {
    let root = fixture();
    let source = r#"module route.hir;
@id("app.main")
fn main() -> i64
{
    let mut text = bytes_zeroed(1usize);
    while false {
        text = bytes_zeroed(2usize);
        false
    }
    0
}
"#;
    fs::write(root.join("hir-invalid.spx"), source).unwrap();
    let checked = cli(&root, &["hir-invalid.spx", "--json"]);
    assert_eq!(checked.status.code(), Some(1));
    assert!(checked.stderr.is_empty());
    // The self-concat also fails ownership (SPX-O101), so check reports one
    // JSON diagnostic per line; the HIR validation finding must be among them.
    let stdout = String::from_utf8(checked.stdout).unwrap();
    let diagnostics: Vec<serde_json::Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic["code"] == "SPX-U105"
                && diagnostic["location"]["line"] == 7),
        "{stdout}"
    );
}

#[test]
fn actual_diagnostic_writer_preserves_json_human_streams_status_and_original_bytes() {
    let root = fixture();
    let filename = "unicode-é.spx";
    for source in [
        INVALID,
        r#"module route.diagnostics;
@id("app.main")
fn main() -> i64 {
    let mut text = bytes_zeroed(1usize);
    while false { text = bytes_zeroed(2usize); false }
    0
}
"#,
    ] {
        fs::write(root.join(filename), source).unwrap();
        let expected = match semaprax::parse(source, Path::new(filename)) {
            Ok(program) => semaprax::hir::analyze(&program).diagnostics,
            Err(error) => vec![error],
        };
        assert!(expected.iter().any(|d| d.severity.is_error()));
        for json in [false, true] {
            let arguments = if json {
                vec![filename, "--json"]
            } else {
                vec![filename]
            };
            let output = cli(&root, &arguments);
            assert_eq!(output.status.code(), Some(1));
            let original: String = expected
                .iter()
                .map(|d| {
                    if json {
                        format!("{}\n", d.json())
                    } else {
                        format!("{d}\n")
                    }
                })
                .collect();
            if json {
                assert_eq!(output.stdout, original.as_bytes());
                assert!(output.stderr.is_empty());
            } else {
                assert_eq!(output.stderr, original.as_bytes());
                assert!(output.stdout.is_empty());
            }
            #[cfg(unix)]
            {
                // A read-only descriptor deterministically refuses the actual
                // selected stream without replacing the compiler's status1.
                let read_only = fs::File::open("/dev/null").unwrap();
                let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
                command.arg("check").args(&arguments).current_dir(&root);
                if json {
                    command.stdout(std::process::Stdio::from(read_only));
                } else {
                    command.stderr(std::process::Stdio::from(read_only));
                }
                assert_eq!(command.output().unwrap().status.code(), Some(1));
            }
            assert_eq!(fs::read_to_string(root.join(filename)).unwrap(), source);
        }
    }
}

fn lint_rows(root: &Path, source: &str) -> Vec<serde_json::Value> {
    let path = root.join("lint.spx");
    fs::write(&path, source).unwrap();
    let result = cli(root, &["lint.spx", "--lint", "--json"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    assert!(result.stderr.is_empty());
    assert_eq!(fs::read_to_string(path).unwrap(), source);
    String::from_utf8(result.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The rule `code` reports exactly the lines of `source` that end in `//!`, and
/// the review names each finding with one of `subjects` and `labels`.
fn marked_findings(source: &str, code: &str, subjects: &[&str], labels: &[&str]) {
    let root = fixture();
    let mut rows = lint_rows(&root, source);
    let summary = rows.pop().unwrap();
    assert_eq!(summary["status"], "verified", "{summary}");
    let found: Vec<_> = rows
        .iter()
        .filter(|row| row["code"] == code)
        .map(|row| row["location"]["line"].as_u64().unwrap() as usize)
        .collect();
    let marked = source.lines().enumerate();
    let marked: Vec<_> = marked
        .filter(|(_, line)| line.ends_with("//!"))
        .map(|(index, _)| index + 1)
        .collect();
    assert_eq!(found, marked, "{rows:#?}");
    let review = cli(&root, &["lint.spx", "--lint", "--review", "--json"]);
    assert!(review.status.success(), "{review:?}");
    let review: serde_json::Value = serde_json::from_slice(&review.stdout).unwrap();
    assert_eq!(review["counts"][code], marked.len());
    let mut seen: Vec<_> = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["code"] == code)
        .map(|row| row["subject"].as_str().unwrap())
        .collect();
    seen.sort_unstable();
    seen.dedup();
    let mut expected = subjects.to_vec();
    expected.sort_unstable();
    assert_eq!(seen, expected);
    let lines = cli(&root, &["lint.spx", "--lint", "--review", "--lines"]);
    let lines = String::from_utf8(lines.stdout).unwrap();
    for label in labels {
        assert!(lines.contains(&format!(" {label}\n")), "{lines}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_inert_discards_are_explicit_and_location_sorted() {
    let root = fixture();
    let source = r#"module lint;
@id("app.main")
fn main() -> i64 {
    1 + 2;
    let _hint = 8;
    let answer = _hint + _hint;
    true;
    answer
}
"#;
    let rows = lint_rows(&root, source);
    assert_eq!(rows.len(), 4, "{rows:?}");
    for (row, (code, needle)) in rows.iter().zip([
        ("SPX-LINT001", "1 + 2"),
        ("SPX-LINT002", "_hint +"),
        ("SPX-LINT001", "true"),
    ]) {
        assert_eq!(row["code"], code);
        assert_eq!(row["path"], "lint.spx");
        assert_eq!(row["severity"], "warning");
        assert_eq!(row["location"]["start"], source.find(needle).unwrap());
        assert!(!row["help"].as_str().unwrap().is_empty());
    }
    assert_eq!(
        rows[3]["lint"],
        serde_json::json!({
            "schema":"semaprax.lint.v1","total":3,"shown":3,"omitted":0
        })
    );
    let ordinary = cli(&root, &["lint.spx", "--json"]);
    assert!(ordinary.status.success() && ordinary.stderr.is_empty());
    let plain: serde_json::Value = serde_json::from_slice(&ordinary.stdout).unwrap();
    assert!(plain.get("lint").is_none());
    assert_eq!(plain["revision"], rows[3]["revision"]);
    let human = cli(&root, &["lint.spx", "--lint"]);
    assert!(human.status.success());
    let stderr = String::from_utf8(human.stderr).unwrap();
    assert_eq!(stderr.matches("SPX-LINT001").count(), 2);
    assert_eq!(stderr.matches("SPX-LINT002").count(), 1);
    assert!(String::from_utf8(human.stdout)
        .unwrap()
        .contains("lint warnings 3, shown 3, omitted 0"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_excludes_possible_failures_calls_assignments_and_explicit_discards() {
    let root = fixture();
    let rows = lint_rows(
        &root,
        r#"module lint;
@id("app.read")
fn read(_param: i64) -> i64 { _param }
@id("app.main")
fn main() -> i64 {
    let _ = 1 + 2;
    let _unused = 3;
    let mut _written = 9;
    _written = 10;
    read(4);
    9223372036854775807 + 1;
    9 / 0;
    9 % 0;
    6 / 2;
    1
}
"#,
    );
    // The verifier reports overflow separately from the two lint rows.
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert_eq!(rows[0]["code"], "SPX-S114");
    assert_eq!(rows[0]["location"]["line"], 11);
    assert_eq!(rows[1]["code"], "SPX-LINT014");
    assert_eq!(rows[1]["location"]["line"], 10);
    assert_eq!(rows[2]["code"], "SPX-LINT001");
    assert_eq!(rows[2]["location"]["line"], 14);
    assert_eq!(rows[3]["lint"]["total"], 2);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_tracks_sibling_binding_identities_and_refuses_shadowing_as_usual() {
    let root = fixture();
    let source = r#"module lint;
@id("app.main")
fn main() -> i64 {
    if true { let _v = 1; _v + _v } else { let _v = 2; _v }
}
"#;
    let rows = lint_rows(&root, source);
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert_eq!(rows[0]["code"], "SPX-LINT002");
    assert_eq!(rows[1]["code"], "SPX-LINT002");
    assert_eq!(rows[0]["location"]["start"], source.find("_v +").unwrap());
    assert_eq!(rows[1]["location"]["start"], source.rfind("_v").unwrap());
    for bad in [
        INVALID,
        "module lint; @id(\"app.main\") fn main()->i64 { 2; let _v = 1; let _v = 2; _v }",
        "module lint; @id(\"app.main\") fn main()->i64 { 2; missing }",
        "module lint; @id(\"app.main\") fn main()->i64 { 2; \"owned\"; 0 }",
    ] {
        fs::write(root.join("lint.spx"), bad).unwrap();
        let ordinary = cli(&root, &["lint.spx", "--json"]);
        assert_eq!(ordinary.status.code(), Some(1));
        same_result(&ordinary, &cli(&root, &["lint.spx", "--lint", "--json"]));
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_bounds_deterministic_output_and_rejects_misuse() {
    let root = fixture();
    let source = format!(
        "module lint; @id(\"app.main\") fn main()->i64 {{ {} 1 }}",
        "2; ".repeat(70)
    );
    let rows = lint_rows(&root, &source);
    assert_eq!(rows.len(), 65);
    assert_eq!(
        rows[64]["lint"],
        serde_json::json!({
            "schema":"semaprax.lint.v1","total":70,"shown":64,"omitted":6
        })
    );
    let args = ["lint.spx", "--lint", "--json"];
    same_result(&cli(&root, &args), &cli(&root, &args));
    fs::write(root.join("semaprax.toml"), VALID).unwrap();
    fs::write(root.join("large.spx"), vec![b' '; (1 << 20) + 1]).unwrap();
    for args in [
        &[".", "--lint", "--review", "--json"][..],
        &["semaprax.toml", "--lint", "--fix-plan"],
        &["src", "--lint"],
        &["large.spx", "--lint"],
        &["lint.spx", "--lint", "--extra"],
        &["lint.spx", "--lint", "--json", "--json"],
    ] {
        let refusal = cli(&root, args);
        assert_eq!(refusal.status.code(), Some(2));
        assert!(refusal.stdout.is_empty());
        assert_eq!(
            refusal.stderr,
            b"expected semaprax check <file|project> --lint [--json]\nhint: run `semaprax check --help` for usage\n"
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_unused_locals_require_unambiguous_literal_declarations() {
    let root = fixture();
    let source = r#"module lint;
@id("app.echo")
fn echo(x: i64) -> i64 { x }
@id("app.main")
fn main() -> i64 {
    let forgotten = 5;
    let intentional = echo(3);
    let used = 2;
    let _unused = true;
    let mut counter = 7;
    counter = 9;
    let another = false;
    echo(used)
}
"#;
    let rows = lint_rows(&root, source);
    assert_eq!(rows.len(), 4, "{rows:?}");
    for (row, (name, code)) in rows.iter().zip([
        ("forgotten", "SPX-LINT003"),
        ("intentional", "SPX-LINT014"),
        ("another", "SPX-LINT003"),
    ]) {
        assert_eq!(row["code"], code);
        let start = source.find(name).unwrap();
        assert_eq!(row["location"]["start"], start);
        assert_eq!(row["location"]["end"], start + name.len());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_unused_conservatively_skips_ambiguous_scopes_and_projections() {
    let root = fixture();
    for source in [
        r#"module lint;
@id("app.main") fn main() -> i64 {
    if true { let item = 9; item } else { let item = 0; 1 }
}"#,
        r#"module lint;
@id("app.main") fn main() -> i64 {
    let offset = 2;
    let callback = fn(value:i64)->i64 { value + offset };
    callback(40)
}"#,
        r#"module lint;
@id("app.point") record Point { @id("app.point.x") x: i64, }
@id("app.main") fn main() -> i64 {
    let coordinate = 3;
    let point = Point { x: coordinate };
    point.x
}"#,
    ] {
        let rows = lint_rows(&root, source);
        assert_eq!(rows.last().unwrap()["lint"]["total"], 0, "{rows:?}");
    }
    fs::remove_dir_all(root).unwrap();
}

fn guide_result(root: &Path, guide: &str, run: bool, status: i32) -> serde_json::Value {
    fs::write(root.join("guide.md"), guide).unwrap();
    let mut args = vec!["guide.md", "--examples"];
    if run {
        args.push("--run");
    }
    args.push("--json");
    let output = cli(root, &args);
    assert_eq!(output.status.code(), Some(status), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(fs::read_to_string(root.join("guide.md")).unwrap(), guide);
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    let doc: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["schema"], "semaprax.doc-examples.v1");
    assert_eq!(doc["run"], run);
    assert_eq!(
        doc["guide"],
        semaprax::audit_capsule::sha256_digest(guide.as_bytes())
    );
    doc
}

#[test]
fn doc_examples_checked_guide_requires_explicit_runtime_consent() {
    let root = fixture();
    let guide = include_str!("../docs/DOC-EXAMPLES-V1.md");
    let check = guide_result(&root, guide, false, 1);
    assert_eq!(check["passed"], 2);
    assert_eq!(check["failed"], 0);
    assert_eq!(check["deferred"], 1);
    assert_eq!(check["examples"][2]["result"], "deferred");
    assert_eq!(
        check["examples"][2]["actual"],
        serde_json::json!({"kind":"deferred"})
    );
    let report = guide_result(&root, guide, true, 0);
    assert_eq!(report["total"], 3);
    assert_eq!(report["passed"], 3);
    let rows = &report["examples"];
    let lines = guide
        .lines()
        .enumerate()
        .filter(|(_, s)| *s == "```semaprax");
    for (index, (line, _)) in lines.enumerate() {
        assert_eq!(rows[index]["ordinal"], index + 1);
        assert_eq!(rows[index]["line"], line + 1);
    }
    assert_eq!(rows[0]["actual"]["kind"], "checked");
    assert_eq!(rows[1]["actual"]["codes"][0], "SPX-P220");
    assert_eq!(rows[2]["expected"]["value"], "42");
    assert_eq!(rows[2]["actual"]["value"], "42");
    assert!(rows[2]["actual"]["steps"].as_u64().unwrap() > 0);
    let args = ["guide.md", "--examples", "--run", "--json"];
    same_result(&cli(&root, &args), &cli(&root, &args));
    let human = cli(&root, &args[..3]);
    assert!(human.status.success() && human.stderr.is_empty());
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.contains("passed expected returns 42 observed returned 42"));
    assert!(text.ends_with("3 examples, 3 passed, 0 failed, 0 deferred\n"));
    fs::remove_dir_all(root).unwrap();
}

fn guide_module(source: &str) -> String {
    let canonical = semaprax::format::canonical(&semaprax::parse(source, "example.spx").unwrap());
    format!("```semaprax\n{canonical}```\n")
}

#[test]
fn doc_examples_reject_stale_claims_and_keep_reporting() {
    let root = fixture();
    let good = guide_module(VALID);
    let guide = format!(
        "<!-- expect: SPX-P220 -->\n```semaprax\n{INVALID}```\n\
        <!-- expect: SPX-P104 -->\n{good}\
        <!-- returns: 41 -->\n{good}\
        ```semaprax\n{VALID}```\n{good}"
    );
    let doc = guide_result(&root, &guide, true, 1);
    assert_eq!(doc["passed"], 1);
    assert_eq!(doc["failed"], 4);
    let rows = &doc["examples"];
    assert_eq!(rows[0]["actual"]["codes"][0], "SPX-P104");
    assert_eq!(rows[0]["actual"]["line"], 3);
    assert_eq!(rows[0]["actual"]["column"], 1);
    assert_eq!(rows[1]["actual"]["kind"], "unexpected_success");
    assert_eq!(rows[2]["actual"]["value"], "42");
    assert_eq!(rows[3]["actual"]["kind"], "noncanonical");
    assert_eq!(rows[4]["result"], "passed");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn doc_examples_bind_original_bytes_and_ignore_quoted_examples() {
    let root = fixture();
    let guide = format!(
        "````md\n<!-- returns: bad -->\n```semaprax\n{INVALID}```\n````\n\
        ~~~text\n```semaprax\n{INVALID}```\n~~~\n\
        <!-- expect: SPX-P104 -->\n\n```semaprax\n{INVALID}```\n{}",
        guide_module(VALID)
    );
    let lf = guide_result(&root, &guide, false, 0);
    let crlf = guide_result(&root, &guide.replace('\n', "\r\n"), false, 0);
    assert_ne!(lf["guide"], crlf["guide"]);
    assert_eq!(lf["passed"], 2);
    assert_eq!(crlf["passed"], 2);
    assert_eq!(
        crlf["examples"][0]["source"],
        semaprax::audit_capsule::sha256_digest(b"not a module\r\n")
    );
    assert_ne!(lf["examples"][1]["source"], crlf["examples"][1]["source"]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn doc_examples_pure_runtime_is_bounded_and_only_runs_marked_blocks() {
    let root = fixture();
    let fail = guide_module(&VALID.replace("42", "1 / 0"));
    let effects = guide_module(
        r#"module test.effects;
permit { clock.read }
@id("app.main") fn main() -> i64 uses { clock.read } { 42 }"#,
    );
    let forever = guide_module(&VALID.replace("42", "while true { 0 } 0"));
    let returns = "<!-- returns: 0 -->\n";
    let guide = format!("{fail}{returns}{fail}{returns}{effects}{returns}{forever}");
    let doc = guide_result(&root, &guide, true, 1);
    assert_eq!(doc["failed"], 3, "{doc}");
    let rows = &doc["examples"];
    assert_eq!(rows[0]["actual"]["kind"], "checked");
    assert_eq!(rows[1]["actual"]["kind"], "language_failure", "{doc}");
    assert_eq!(
        rows[1]["actual"]["status"]["domain_id"],
        "semaprax.arithmetic.v1"
    );
    assert_eq!(rows[2]["actual"]["kind"], "unsupported_effects", "{doc}");
    assert_eq!(rows[3]["actual"]["kind"], "fuel_exhausted", "{doc}");
    assert_eq!(rows[3]["actual"]["steps"], 100000);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn doc_examples_malformed_or_oversized_input_never_emits_a_partial_report() {
    let root = fixture();
    let args = ["guide.md", "--examples", "--run", "--json"];
    let refuse = |bytes: &[u8], reason: &str| {
        fs::write(root.join("guide.md"), bytes).unwrap();
        let out = cli(&root, &args);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(reason),
            "{out:?}"
        );
    };
    refuse(b"plain", "no semaprax examples");
    refuse(&[0xff], "UTF-8");
    refuse(&vec![b'a'; (1 << 20) + 1], "1 MiB");
    let good = guide_module(VALID);
    refuse(good.repeat(65).as_bytes(), "too many examples");
    refuse(
        format!("```semaprax\n{}\n```\n", "x".repeat(65536)).as_bytes(),
        "invalid example size",
    );
    for (tail, reason) in [
        ("```semaprax\n", "unclosed fence"),
        ("```semaprax\n \n```\n", "invalid example size"),
        ("```semaprax,ignore\n", "invalid semaprax fence"),
        ("<!-- returns: 01 -->", "malformed example marker"),
        ("<!-- returns: +1 -->", "malformed example marker"),
        ("<!-- returns: -0 -->", "malformed example marker"),
        (
            "<!-- returns: 9223372036854775808 -->",
            "malformed example marker",
        ),
        ("<!-- expect: P104 -->", "malformed example marker"),
        ("<!-- expect: SPX-P104 -->", "unbound example marker"),
        ("<!-- returns: 1 -->\n```sh\n", "misplaced example marker"),
        (
            "<!-- returns: 1 -->\n<!-- expect: SPX-P104 -->",
            "duplicate example marker",
        ),
        ("hello\rthere", "invalid text"),
        ("hello\0there", "invalid text"),
    ] {
        refuse(format!("{good}{tail}").as_bytes(), reason);
    }
    for bad in [
        &["guide.md", "--examples", "--run", "--run"][..],
        &["guide.md", "--examples", "--json", "--run"],
        &["guide.md", "--examples", "--bad"],
        &["guide.spx", "--examples"],
    ] {
        let out = cli(&root, bad);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_fatal_warnings_preserves_reports_and_promotes_both_sources() {
    let root = fixture();
    let many = format!(
        "module lint; @id(\"app.main\") fn main()->i64 {{ {} 1 }}",
        "2; ".repeat(70)
    );
    for (source, normal, fatal) in [
        (VALID, 0, 0),
        ("module route.valid; fn main() -> i64 { 42 }\n", 0, 0),
        (
            "module route.valid; fn f() -> i64 { 42 } fn main() -> i64 { f() }\n",
            0,
            1,
        ),
        (&many, 0, 1),
        (INVALID, 1, 1),
    ] {
        fs::write(root.join("lint.spx"), source).unwrap();
        for json in [false, true] {
            let mut advisory = vec!["lint.spx", "--lint"];
            let mut strict = vec!["lint.spx", "--lint", "--fatal-warnings"];
            if json {
                advisory.push("--json");
                strict.push("--json");
            }
            let original = cli(&root, &advisory);
            let gated = cli(&root, &strict);
            assert_eq!(original.status.code(), Some(normal), "{original:?}");
            assert_eq!(gated.status.code(), Some(fatal), "{gated:?}");
            assert_eq!(original.stdout, gated.stdout);
            assert_eq!(original.stderr, gated.stderr);
        }
    }
    fs::remove_dir_all(root).unwrap();
}

fn lint_plan(root: &Path, source: &str, status: i32) -> serde_json::Value {
    fs::write(root.join("lint.spx"), source).unwrap();
    let args = ["lint.spx", "--lint", "--fix-plan", "--json"];
    let result = cli(root, &args);
    assert_eq!(result.status.code(), Some(status), "{result:?}");
    assert!(result.stderr.is_empty(), "{result:?}");
    assert_eq!(fs::read_to_string(root.join("lint.spx")).unwrap(), source);
    let doc: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(doc["schema"], "semaprax.lint-fix.v1");
    assert_eq!(
        doc["source"],
        semaprax::audit_capsule::sha256_digest(source.as_bytes())
    );
    doc
}

fn lint_preview(root: &Path, plan: &serde_json::Value) -> Output {
    cli(
        root,
        &[
            "lint.spx",
            "--lint",
            "--fix-preview",
            plan["source"].as_str().unwrap(),
        ],
    )
}

#[test]
fn lint_fix_plan_replays_exact_bytes_preserving_comments_and_manual_findings() {
    let root = fixture();
    let source = r#"// café 🐝
module lint;
@id("app.main")
fn main() -> i64 {
    1 + 2;
    true;
    let orphan = 4;
    9; // preserve this explanation
    let _hint = 8;
    _hint + 1
}
"#
    .replace('\n', "\r\n");
    let plan = lint_plan(&root, &source, 0);
    assert_eq!(plan, lint_plan(&root, &source, 0));
    assert_eq!(plan["status"], "ready", "{plan}");
    assert_eq!(plan["total"], 5);
    assert_eq!(plan["candidate"]["remaining"], 2);
    assert_eq!(plan["manual"][0]["reason"], "requires_isolated_line");
    assert_eq!(plan["manual"][1]["reason"], "requires_rename");
    let start = source.find("    1 + 2;").unwrap();
    assert_eq!(
        plan["edits"][0],
        serde_json::json!({"code":"SPX-LINT001","line":5,"start":start,"end":start+"    1 + 2;\r\n".len(),"replacement":""})
    );
    assert_eq!(plan["edits"][2]["start"], source.find("orphan").unwrap());
    assert_eq!(plan["edits"][2]["replacement"], "_");
    let expected = source
        .replace("    1 + 2;\r\n    true;\r\n", "")
        .replace("let orphan", "let _orphan");
    let preview = lint_preview(&root, &plan);
    assert!(
        preview.status.success() && preview.stderr.is_empty(),
        "{preview:?}"
    );
    assert_eq!(preview.stdout, expected.as_bytes());
    assert_eq!(
        plan["candidate"]["source"],
        semaprax::audit_capsule::sha256_digest(preview.stdout.as_slice())
    );
    assert_eq!(
        plan["candidate"]["revision"],
        semaprax::graph::revision(&semaprax::parse(&expected, "lint.spx").unwrap())
    );
    assert_eq!(fs::read_to_string(root.join("lint.spx")).unwrap(), source);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    let human = cli(&root, &["lint.spx", "--lint", "--fix-plan"]);
    assert!(human.status.success() && human.stderr.is_empty());
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(
        text.contains("delete line")
            && text.contains("insert _")
            && text.contains("requires_rename")
    );
    let again = lint_plan(&root, &expected, 0);
    assert_eq!(again["status"], "manual");
    assert_eq!(again["edits"], serde_json::json!([]));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_fix_plan_suppresses_name_collisions_reserved_names_and_shared_lines() {
    let root = fixture();
    let source = r#"module lint;
@id("app.main") fn main() -> i64 {
    let _taken = 2;
    let taken = 1;
    let if1 = 7;
    1; 2;
    9 / 0;
    42
}"#;
    let doc = lint_plan(&root, source, 0);
    assert_eq!(doc["status"], "manual", "{doc}");
    assert_eq!(doc["total"], 4);
    assert_eq!(doc["manual"][0]["reason"], "name_collision");
    assert_eq!(doc["manual"][1]["reason"], "reserved_name");
    assert_eq!(doc["manual"][2]["reason"], "requires_isolated_line");
    assert_eq!(doc["manual"][3]["reason"], "requires_isolated_line");
    assert_eq!(doc["edits"], serde_json::json!([]));
    assert!(doc["candidate"].is_null());
    let clean = lint_plan(&root, VALID, 0);
    assert_eq!(clean["status"], "clean");
    let preview = lint_preview(&root, &clean);
    assert_eq!(preview.status.code(), Some(1));
    assert!(preview.stdout.is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_fix_plan_rejects_truncation_new_findings_and_lost_reads() {
    let root = fixture();
    for (body, reason) in [
        ("let n = 1;\n    n;".to_owned(), "lint_findings_changed"),
        ("let _n = 1;\n    _n;".to_owned(), "lint_findings_changed"),
        ("1;\n".repeat(65), "too_many_findings"),
    ] {
        let source =
            format!("module lint; @id(\"app.main\") fn main() -> i64 {{\n    {body}\n    42\n}}\n");
        let doc = lint_plan(&root, &source, 1);
        assert_eq!(doc["status"], "refused");
        assert_eq!(doc["reason"], reason, "{doc}");
        assert_eq!(doc["edits"], serde_json::json!([]));
        assert!(doc["candidate"].is_null());
        let preview = lint_preview(&root, &doc);
        assert_eq!(preview.status.code(), Some(1));
        assert!(preview.stdout.is_empty());
        assert_eq!(fs::read_to_string(root.join("lint.spx")).unwrap(), source);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_fix_preview_refuses_stale_even_when_graph_revision_matches() {
    let root = fixture();
    let source = "module lint; fn main() -> i64 {\n    2;\n    42\n}\n";
    let doc = lint_plan(&root, source, 0);
    assert_eq!(doc["status"], "ready", "{doc}");
    let drifted = format!("\n{source}");
    let fresh = lint_plan(&root, &drifted, 0);
    assert_eq!(doc["revision"], fresh["revision"]);
    assert_ne!(doc["source"], fresh["source"]);
    let refused = lint_preview(&root, &doc);
    assert_eq!(refused.status.code(), Some(1));
    assert!(refused.stdout.is_empty());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("stale_source"));
    assert_eq!(fs::read_to_string(root.join("lint.spx")).unwrap(), drifted);
    for args in [
        &["lint.spx", "--lint", "--fix-preview", "sha256:abc"][..],
        &["lint.spx", "--lint", "--fix-preview", "digest", "--json"],
        &["lint.spx", "--lint", "--fix-preview"],
        &["lint.spx", "--lint", "--fix-plan", "--fatal-warnings"],
        &["lint.spx", "--lint", "--json", "--fatal-warnings"],
    ] {
        let out = cli(&root, args);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
    }
    for source in [INVALID, "module lint; fn main() -> i64 { missing }"] {
        fs::write(root.join("lint.spx"), source).unwrap();
        let out = cli(&root, &["lint.spx", "--lint", "--fix-plan", "--json"]);
        assert_eq!(out.status.code(), Some(1));
        assert!(!String::from_utf8_lossy(&out.stdout).contains("semaprax.lint-fix.v1"));
        assert_eq!(fs::read_to_string(root.join("lint.spx")).unwrap(), source);
    }
    fs::remove_dir_all(root).unwrap();
}

fn overlay_project() -> PathBuf {
    let root = fixture();
    fs::create_dir(root.join("src")).unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    for path in [
        "semaprax.toml",
        "src/core.spx",
        "src/app.spx",
        "src/tests.spx",
    ] {
        fs::copy(example.join(path), root.join(path)).unwrap();
    }
    root
}

fn overlay_input(root: &Path, rows: serde_json::Value) -> serde_json::Value {
    let base = cli(root, &["semaprax.toml", "--json"]);
    assert!(base.status.success(), "{base:?}");
    let doc: serde_json::Value = serde_json::from_slice(&base.stdout).unwrap();
    serde_json::json!({"schema":"semaprax.project-overlay.v1","base_revision":doc["revision"],"overlays":rows})
}

fn overlay_cli(root: &Path, input: &[u8], compare: bool) -> Output {
    use std::io::Write;
    use std::process::Stdio;
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    cmd.current_dir(root)
        .args(["check", "semaprax.toml", "--overlay"]);
    if compare {
        cmd.arg("--compare-cold");
    }
    let mut child = cmd
        .arg("--json")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

fn overlay_report(
    root: &Path,
    req: &serde_json::Value,
    compare: bool,
    status: i32,
) -> serde_json::Value {
    let out = overlay_cli(root, req.to_string().as_bytes(), compare);
    assert_eq!(out.status.code(), Some(status), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["schema"], "semaprax.project-overlay-report.v1");
    report
}

fn overlay_source(source: &str) -> String {
    semaprax::format::canonical(&semaprax::parse(source, "overlay.spx").unwrap())
}

#[test]
fn project_overlay_provider_edit_reuses_ast_and_matches_fresh_graph_without_publication() {
    use serde_json::json;
    let root = overlay_project();
    let path = root.join("src/core.spx");
    let core = fs::read_to_string(&path).unwrap();
    let edited = overlay_source(&core.replace("left + right", "left + right + 1"));
    let mut req = overlay_input(&root, json!([{"path":"src/core.spx","source":edited}]));
    let report = overlay_report(&root, &req, true, 0);
    assert_eq!(report, overlay_report(&root, &req, true, 0));
    assert_eq!(report["status"], "verified");
    assert_eq!(report["base_revision"], req["base_revision"]);
    assert_ne!(report["revision"], req["base_revision"]);
    assert_eq!(report["changed"], json!(["src/core.spx"]));
    assert_eq!(report["invalidated_sources"], report["changed"]);
    assert_eq!(report["work"]["modules_parsed"], 1);
    assert_eq!(report["work"]["modules_reused"], 2);
    assert_eq!(report["work"]["full_cross_file_checks"], true);
    assert_eq!(report["work"]["full_link_and_profile_admission"], true);
    assert_eq!(report["work"]["full_HIR_validation"], true);
    assert_eq!(report["cold"]["matched"], true);
    assert_eq!(report["cold"]["work"]["modules_parsed"], 3);
    assert_eq!(report["cold"]["work"]["checked_HIR_reused"], 0);
    assert_eq!(
        report["dependencies"]["base"]["direct"],
        json!(["src/app.spx", "src/tests.spx"])
    );
    assert_eq!(
        report["dependencies"]["candidate"],
        report["dependencies"]["base"]
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), core);
    req["overlays"][0]["source"] = json!(core);
    let unchanged = overlay_report(&root, &req, false, 0);
    assert_eq!(unchanged["revision"], req["base_revision"]);
    assert_eq!(unchanged["work"]["modules_parsed"], 0);
    assert_eq!(unchanged["work"]["checked_HIR_reused"], 3);
    assert_eq!(unchanged["changed"], json!([]));
    assert!(unchanged["cold"].is_null());
    // An ordinary authenticated build on the same bytes is a separate oracle.
    fs::write(&path, edited).unwrap();
    assert_eq!(
        overlay_input(&root, json!([]))["base_revision"],
        report["revision"]
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn project_overlay_joint_api_change_rechecks_callers_and_refuses_broken_provider() {
    use serde_json::json;
    let root = overlay_project();
    let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();
    let core = read("src/core.spx");
    let provider = overlay_source(
        &core
            .replace(
                "fn add(left: i64, right: i64)",
                "fn add(left: i64, right: i64, extra: i64)",
            )
            .replace("left + right", "left + right + extra"),
    );
    let mut req = overlay_input(&root, json!([{"path":"src/core.spx","source":provider}]));
    let broken = overlay_report(&root, &req, true, 1);
    assert_eq!(broken["status"], "rejected", "{broken}");
    assert_eq!(broken["cold"]["matched"], true);
    assert!(broken["total"].as_u64().unwrap() > 0);
    assert!(broken.get("revision").is_none());
    let app =
        overlay_source(&read("src/app.spx").replace("divide(4, 2), 2))", "divide(4, 2), 2), 0)"));
    let tests = overlay_source(&read("src/tests.spx").replace("add(19, 23)", "add(19, 23, 0)"));
    req["overlays"] = json!([{"path":"src/core.spx","source":provider},
        {"path":"src/app.spx","source":app},{"path":"src/tests.spx","source":tests}]);
    let joint = overlay_report(&root, &req, true, 0);
    assert_eq!(joint["cold"]["matched"], true);
    assert_eq!(
        joint["changed"],
        json!(["src/app.spx", "src/core.spx", "src/tests.spx"])
    );
    req["overlays"].as_array_mut().unwrap().reverse();
    assert_eq!(joint, overlay_report(&root, &req, true, 0));
    assert_eq!(read("src/core.spx"), core);
    assert_eq!(
        overlay_input(&root, json!([]))["base_revision"],
        req["base_revision"]
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn project_overlay_distinguishes_direct_transitive_and_changed_module_edges() {
    use serde_json::json;
    let root = overlay_project();
    let manifest = root.join("semaprax.toml");
    let text = fs::read_to_string(&manifest)
        .unwrap()
        .replace("\"src/core.spx\"", "\"src/bridge.spx\", \"src/core.spx\"");
    fs::write(manifest, text).unwrap();
    let bridge = overlay_source(
        r#"module calculator.bridge;
use function @id("calculator.add") from calculator.core as add;
@id("calculator.bridge.plus") fn plus(a: i64,b: i64) -> i64 { add(a,b) }"#,
    );
    let app = overlay_source(
        r#"module calculator.app;
use function @id("calculator.bridge.plus") from calculator.bridge as plus;
@id("calculator.app.main") fn main() -> i64 { plus(19,23) }"#,
    );
    fs::write(root.join("src/bridge.spx"), bridge).unwrap();
    fs::write(root.join("src/app.spx"), app).unwrap();
    let core = fs::read_to_string(root.join("src/core.spx"))
        .unwrap()
        .replace("left + right", "left - right");
    let mut req = overlay_input(&root, json!([{"path":"src/core.spx","source":core}]));
    let doc = overlay_report(&root, &req, false, 0);
    assert_eq!(
        doc["dependencies"]["base"]["direct"],
        json!(["src/bridge.spx", "src/tests.spx"])
    );
    assert_eq!(
        doc["dependencies"]["base"]["transitive"],
        json!(["src/app.spx"])
    );
    req["overlays"] = json!([{"path":"src/app.spx","source":include_str!("../examples/calculator-project/src/app.spx")}]);
    let changed = overlay_report(&root, &req, true, 0);
    assert_eq!(
        changed["dependencies"]["added"],
        json!([["src/app.spx", "src/core.spx"]])
    );
    assert_eq!(
        changed["dependencies"]["removed"],
        json!([["src/app.spx", "src/bridge.spx"]])
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn project_overlay_refuses_stale_unauthored_and_noncanonical_proposals() {
    use serde_json::json;
    let root = overlay_project();
    let core = fs::read_to_string(root.join("src/core.spx")).unwrap();
    let mut req = overlay_input(
        &root,
        json!([{"path":"src/core.spx","source":format!("{core}\n")}]),
    );
    let doc = overlay_report(&root, &req, false, 1);
    assert_eq!(doc["status"], "rejected");
    assert_eq!(doc["diagnostics"][0]["code"], "SPX-G170");
    for path in [
        "../other.spx",
        "src/./core.spx",
        "semaprax.toml",
        "dependencies/std.io/0.1.0/io.spx",
    ] {
        req["overlays"][0]["path"] = json!(path);
        let refused = overlay_report(&root, &req, false, 1);
        assert_eq!(refused["reason"], "not_authored_source");
    }
    req["base_revision"] = json!(format!("sha256:{}", "0".repeat(64)));
    assert_eq!(
        overlay_report(&root, &req, false, 1)["reason"],
        "stale_base"
    );
    assert_eq!(fs::read_to_string(root.join("src/core.spx")).unwrap(), core);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn project_overlay_wire_contract_is_closed_and_bounded() {
    use serde_json::json;
    let root = fixture();
    let digest = format!("sha256:{}", "a".repeat(64));
    let row = json!({"path":"src/core.spx","source":"bad"});
    let input = |items: serde_json::Value| {
        json!({"schema":"semaprax.project-overlay.v1","base_revision":digest,"overlays":items})
            .to_string()
    };
    for malformed in [
        input(json!([])),
        input(json!([row, row])),
        input(json!([["src/core.spx", "bad"]])),
        input(json!([{"path":"src/core.spx","source":"bad","other":1}])),
        input(json!([row])).replace("\"overlays\":", "\"overlays\":[],\"overlays\":"),
        input(json!([row])).replace(&digest, "not-a-digest"),
        input(json!([row])).replace("overlay.v1", "overlay.v2"),
        input(json!([row])) + " trailing",
        " ".repeat((1 << 20) + 1),
    ] {
        let out = overlay_cli(&root, malformed.as_bytes(), false);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
    }
    for args in [
        &["semaprax.toml", "--overlay"][..],
        &["other.spx", "--overlay", "--json"],
        &["semaprax.toml", "--overlay", "--json", "--compare-cold"],
    ] {
        let out = cli(&root, args);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
    fs::remove_dir_all(root).unwrap();
}

#[path = "cli_check_routing_v1/closed_pipe.rs"]
mod closed_pipe;
#[path = "cli_check_routing_v1/contract_certificates.rs"]
mod contract_certificates;
#[path = "cli_check_routing_v1/diagnostic_edits.rs"]
mod diagnostic_edits;
#[path = "cli_check_routing_v1/editor_project.rs"]
mod editor_project;
#[path = "cli_check_routing_v1/editor_session.rs"]
mod editor_session;
#[path = "cli_check_routing_v1/explicit_fmt.rs"]
mod explicit_fmt;
#[path = "cli_check_routing_v1/inferred_refusals.rs"]
mod inferred_refusals;
#[path = "cli_check_routing_v1/lint_arguments.rs"]
mod lint_arguments;
#[path = "cli_check_routing_v1/lint_arms.rs"]
mod lint_arms;
#[path = "cli_check_routing_v1/lint_conditions.rs"]
mod lint_conditions;
#[path = "cli_check_routing_v1/lint_contracts.rs"]
mod lint_contracts;
#[path = "cli_check_routing_v1/lint_copies.rs"]
mod lint_copies;
#[path = "cli_check_routing_v1/lint_effects.rs"]
mod lint_effects;
#[path = "cli_check_routing_v1/lint_endless.rs"]
mod lint_endless;
#[path = "cli_check_routing_v1/lint_fallbacks.rs"]
mod lint_fallbacks;
#[path = "cli_check_routing_v1/lint_flow.rs"]
mod lint_flow;
#[path = "cli_check_routing_v1/lint_frames.rs"]
mod lint_frames;
#[path = "cli_check_routing_v1/lint_generated.rs"]
mod lint_generated;
#[path = "cli_check_routing_v1/lint_hostile.rs"]
mod lint_hostile;
#[path = "cli_check_routing_v1/lint_input.rs"]
mod lint_input;
#[path = "cli_check_routing_v1/lint_joined.rs"]
mod lint_joined;
#[path = "cli_check_routing_v1/lint_names.rs"]
mod lint_names;
#[path = "cli_check_routing_v1/lint_prepends.rs"]
mod lint_prepends;
#[path = "cli_check_routing_v1/lint_project.rs"]
mod lint_project;
#[path = "cli_check_routing_v1/lint_rename.rs"]
mod lint_rename;
#[path = "cli_check_routing_v1/lint_repeats.rs"]
mod lint_repeats;
#[path = "cli_check_routing_v1/lint_review.rs"]
mod lint_review;
#[path = "cli_check_routing_v1/lint_unread.rs"]
mod lint_unread;
#[path = "cli_check_routing_v1/lint_usage.rs"]
mod lint_usage;
#[path = "cli_check_routing_v1/lint_vacuous.rs"]
mod lint_vacuous;
#[path = "cli_check_routing_v1/loop_proofs.rs"]
mod loop_proofs;
#[path = "cli_check_routing_v1/project_overlay_session.rs"]
mod project_overlay_session;
#[path = "cli_check_routing_v1/sarif.rs"]
mod sarif;
#[path = "cli_check_routing_v1/source_packet.rs"]
mod source_packet;
#[path = "cli_check_routing_v1/type_detail.rs"]
mod type_detail;
#[path = "cli_check_routing_v1/typed_holes.rs"]
mod typed_holes;
#[path = "cli_check_routing_v1/webapp.rs"]
mod webapp;
