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
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0]["code"], "SPX-LINT001");
    assert_eq!(rows[0]["location"]["line"], 14);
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
        &[".", "--lint"][..],
        &["semaprax.toml", "--lint"],
        &["large.spx", "--lint"],
        &["lint.spx", "--lint", "--extra"],
        &["lint.spx", "--lint", "--json", "--json"],
    ] {
        let refusal = cli(&root, args);
        assert_eq!(refusal.status.code(), Some(2));
        assert!(refusal.stdout.is_empty());
        assert_eq!(
            refusal.stderr,
            b"expected semaprax check <file> --lint [--json]\nhint: run `semaprax check --help` for usage\n"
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
    assert_eq!(rows.len(), 3, "{rows:?}");
    for (row, name) in rows.iter().zip(["forgotten", "another"]) {
        assert_eq!(row["code"], "SPX-LINT003");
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
