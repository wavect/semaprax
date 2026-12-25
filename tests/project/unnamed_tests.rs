//! `fn test_<name>() { … }` without `@id` is a test of a file and of a Project,
//! and every report shows its automatic identity (#3057).

use crate::cli_fixture::cli;
use crate::standalone_cli::{stderr, stdout};
use crate::temp_dir::TempDir;
use std::fs;

const FILE: &str = r#"fn twice(n: i64) -> i64 { n * 2 }

fn test_twice() { assert_eq(twice(3), 6); }

fn test_wrong() { assert_eq(twice(3), 7); }

fn main() -> i64 { twice(21) }
"#;

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "unnamed"
version = "0.1.0"

[modules]
entry = "unnamed.app"
sources = ["src/app.spx", "src/core.spx", "src/tests.spx"]
tests = ["unnamed.tests"]

[exports]
web = ["unnamed.twice"]
"#;

const APP: &str = r#"module unnamed.app;
use function @id("unnamed.twice") from unnamed.core as twice;

@id("unnamed.main")
fn main() -> i64
{
    twice(21)
}
"#;

const CORE: &str = r#"module unnamed.core;

@id("unnamed.twice")
fn twice(n: i64) -> i64
{
    n * 2
}
"#;

/// With this module the scalar link refuses the Project, which then runs as one
/// joined program: it shares a type that owns a text.
const JOINED_CORE: &str = r#"module unnamed.core;

@id("unnamed.note")
record Note
{
    @id("unnamed.note.text")
    text: string,
}

@id("unnamed.length")
fn length(note: borrow Note) -> i64
{
    string_len(note.text)
}

@id("unnamed.twice")
fn twice(n: i64) -> i64
{
    n * 2
}
"#;

const TESTS: &str = r#"module unnamed.tests;
use function @id("unnamed.twice") from unnamed.core as twice;

@id("unnamed.tests.main")
fn main() -> i64
{
    0
}

fn test_twice() { assert_eq(twice(3), 6); }

fn test_wrong() { assert_eq(twice(3), 7); }
"#;

#[test]
fn a_test_of_a_file_needs_no_identity_and_no_result() {
    let root = TempDir::new("unnamed-tests-file");
    let path = root.join("sums.spx");
    fs::write(&path, FILE).unwrap();
    let ran = cli(root.path(), &["test", "sums.spx", "--json"]);
    assert_eq!(ran.status.code(), Some(1), "{}", stderr(&ran));
    let report: serde_json::Value = serde_json::from_str(&stdout(&ran)).unwrap();
    let tests = report["tests"].as_array().unwrap();
    let rows: Vec<_> = tests
        .iter()
        .map(|test| {
            (
                test["stable_id"].as_str().unwrap(),
                test["passed"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("auto:sums.test_twice", true),
            ("auto:sums.test_wrong", false)
        ]
    );

    fs::write(&path, FILE.replace("7", "6")).unwrap();
    for target in [&["--target", "native"][..], &["--summary"][..]] {
        let mut arguments = vec!["test", "sums.spx"];
        arguments.extend(target);
        let ran = cli(root.path(), &arguments);
        assert!(ran.status.success(), "{arguments:?}: {}", stderr(&ran));
    }
}

#[test]
fn a_test_of_a_project_needs_no_identity_and_no_result() {
    for core in [CORE, JOINED_CORE] {
        project_reports_automatic_identities(core);
    }
}

fn project_reports_automatic_identities(core: &str) {
    let root = TempDir::new("unnamed-tests-project");
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("semaprax.toml"), MANIFEST).unwrap();
    fs::write(root.join("src/app.spx"), APP).unwrap();
    fs::write(root.join("src/core.spx"), core).unwrap();
    fs::write(root.join("src/tests.spx"), TESTS).unwrap();
    // A Project runs only canonical source; `fmt` writes the omitted result.
    let formatted = cli(root.path(), &["fmt", "."]);
    assert!(formatted.status.success(), "{}", stderr(&formatted));

    let ran = cli(root.path(), &["test"]);
    assert_eq!(ran.status.code(), Some(1));
    let report = stderr(&ran);
    assert!(
        report.contains("failed auto:unnamed.tests.test_wrong: returned 1"),
        "{report}"
    );
    assert!(!report.contains("is not a test case"), "{report}");

    let listed = cli(root.path(), &["test", ".", "--list", "--lines"]);
    assert_eq!(
        stdout(&listed),
        "auto:unnamed.tests.test_twice\nauto:unnamed.tests.test_wrong\n"
    );
    let selected = cli(
        root.path(),
        &[
            "test",
            ".",
            "--case",
            "auto:unnamed.tests.test_twice",
            "--summary",
        ],
    );
    assert!(selected.status.success(), "{}", stderr(&selected));
    assert_eq!(stdout(&selected), "selected 1 passed 0 failed\n");
}
