//! `semaprax test <before> --against <after> --only <stable-id>...`
//! (docs/PROJECT-TEST-CASES-V1.md, "Keep a change inside its scope").
use super::effect_comparison::{PROJECT_APP, PROJECT_TESTS};
use super::native_test::{NativeFixture, MANIFEST};
use super::*;
use serde_json::{json, Value};

const BEFORE: &str = "module app.main;\n\npermit { process.stdout.write }\n\n\
@id(\"app.double\")\nfn double(n: i64) -> i64\n{\n    n + n\n}\n\n\
@id(\"app.triple\")\nfn triple(n: i64) -> i64\n{\n    double(n) + n\n}\n\n\
@id(\"app.main\")\nfn main() -> i64\n{\n    triple(2) - 6\n}\n";

fn scope(before: &str, after: &str, more: &[&str]) -> (Option<i32>, String) {
    let fixture = temp_dir::TempDir::new_canonical("edit-scope");
    std::fs::write(fixture.join("before.spx"), before).unwrap();
    std::fs::write(fixture.join("after.spx"), after).unwrap();
    std::fs::write(
        fixture.join("scope.txt"),
        "app.double\napp.gone, app.triple\n",
    )
    .unwrap();
    let arguments = [&["test", "before.spx", "--against", "after.spx"], more].concat();
    let output = cli(&fixture, &arguments);
    let text = format!("{}{}", stdout(&output), stderr(&output));
    (output.status.code(), text)
}

fn report(before: &str, after: &str, more: &[&str]) -> (Option<i32>, Value) {
    let (code, text) = scope(before, after, &[&["--json"], more].concat());
    let report = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{error}: {text}"));
    (code, report)
}

#[test]
fn edit_scope_fails_for_a_changed_body_outside_the_listed_ids() {
    let after = BEFORE.replace("    n + n\n", "    n * 2\n");
    let (code, found) = report(BEFORE, &after, &["--only", "app.double"]);
    assert_eq!(code, Some(0), "{found}");
    assert_eq!(found["schema"], "semaprax.edit-scope.v1");
    assert_eq!(found["passed"], true);
    assert_eq!(found["only"], json!(["app.double"]));
    assert_eq!(found["outside"], 0);
    let row = &found["changes"][0];
    assert_eq!(row["stable_id"], "app.double");
    assert_eq!(row["change"], "changed");
    assert_eq!(row["in_scope"], true);
    assert_eq!(row["path"], "after.spx");
    assert_eq!(row["line"], 5);
    assert_ne!(row["before"], row["after"]);
    assert_eq!(found["changes"].as_array().unwrap().len(), 1);

    let (code, text) = scope(BEFORE, &after, &["--only", "app.triple"]);
    assert_eq!(code, Some(1), "{text}");
    for expected in [
        "outside scope: changed app.double at after.spx:5\n",
        "1 of 1 differing declarations are outside the scope\n",
    ] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
}

#[test]
fn edit_scope_ignores_comments_and_layout() {
    let after = BEFORE
        .replace("    n + n\n", "    // twice\n    n\n        + n\n")
        .replace(
            "@id(\"app.triple\")\n",
            "\n\n// three times\n@id(\"app.triple\")\n",
        );
    let (code, found) = report(BEFORE, &after, &["--only", "app.main"]);
    assert_eq!(code, Some(0), "{found}");
    assert_eq!(found["changes"], json!([]));
}

#[test]
fn edit_scope_names_added_and_removed_declarations() {
    let helper = "\n@id(\"app.helper\")\nfn helper() -> i64\n{\n    1\n}\n";
    let after = format!(
        "{}{helper}",
        BEFORE
            .replace(
                "@id(\"app.triple\")\nfn triple(n: i64) -> i64\n{\n    double(n) + n\n}\n\n",
                ""
            )
            .replace("triple(2) - 6", "double(3) - 6")
    );
    let (code, found) = report(BEFORE, &after, &["--only", "app.main"]);
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(found["outside"], 2);
    let rows = found["changes"].as_array().unwrap();
    let row = |id: &str| rows.iter().find(|row| row["stable_id"] == id).unwrap();
    assert_eq!(row("app.helper")["change"], "added");
    assert_eq!(row("app.helper")["before"], Value::Null);
    assert_eq!(row("app.helper")["path"], "after.spx");
    assert_eq!(row("app.triple")["change"], "removed");
    assert_eq!(row("app.triple")["after"], Value::Null);
    assert_eq!(row("app.triple")["path"], "before.spx");
    assert_eq!(row("app.triple")["line"], 11);
    assert_eq!(row("app.main")["in_scope"], true);

    // The scope file lists both, and one ID that no version declares.
    let (code, found) = report(
        BEFORE,
        &after,
        &["--only-file", "scope.txt", "--only", "app.main,app.helper"],
    );
    assert_eq!(code, Some(0), "{found}");
    assert_eq!(found["unknown"], json!(["app.gone"]));
}

#[test]
fn edit_scope_reads_a_rename_that_keeps_its_id_as_no_change() {
    let after = BEFORE
        .replace("fn double(", "fn twice(")
        .replace("double(n) + n", "twice(n) + n");
    let (code, found) = report(BEFORE, &after, &["--only", "app.double"]);
    assert_eq!(code, Some(0), "{found}");
    assert_eq!(found["changes"], json!([]));

    // Another `@id` under the old name is a removal and an addition.
    let moved = BEFORE.replace("@id(\"app.double\")", "@id(\"app.twice\")");
    let (code, found) = report(BEFORE, &moved, &["--only", "app.double"]);
    assert_eq!(code, Some(1), "{found}");
    // The callers of `double` now name another declaration.
    let outside: Vec<(&Value, &Value)> = found["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["in_scope"] == false)
        .map(|row| (&row["stable_id"], &row["change"]))
        .collect();
    assert_eq!(
        json!(outside),
        json!([["app.triple", "changed"], ["app.twice", "added"]]),
        "{found}"
    );
}

#[test]
fn edit_scope_counts_the_module_lines_as_one_declaration() {
    let after = BEFORE.replace(
        "permit { process.stdout.write }",
        "permit { process.stderr.write, process.stdout.write }",
    );
    let (code, text) = scope(BEFORE, &after, &["--only", "app.main"]);
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("outside scope: changed module:app.main at after.spx:1\n"),
        "{text}"
    );
    let (code, text) = scope(BEFORE, &after, &["--only", "module:app.main"]);
    assert_eq!(code, Some(0), "{text}");
}

#[test]
fn edit_scope_takes_two_projects() {
    let manifest = MANIFEST.replace("[dependencies]\nstd.int.decimal = \"=0.1.0\"\n\n", "");
    let project =
        |label: &str, app: &str| NativeFixture::with_project(label, &manifest, app, PROJECT_TESTS);
    let before = project("scope-before", PROJECT_APP);
    let after = project(
        "scope-after",
        &PROJECT_APP.replace(
            "    let path = arg_utf8(0usize);\n",
            "    let count = args_len();\n    let path = arg_utf8(0usize);\n",
        ),
    );
    let compare = |more: &[&str]| {
        let other = after.root.to_str().unwrap();
        let output = before.cli(&[&["test", ".", "--against", other, "--json"], more].concat());
        let shown = format!("{}{}", stdout(&output), stderr(&output));
        let report: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{error}: {shown}"));
        (output.status.code(), report)
    };
    let (code, found) = compare(&["--only", "decimal.command.show"]);
    assert_eq!(code, Some(0), "{found}");
    assert_eq!(found["changes"][0]["stable_id"], "decimal.command.show");
    // NativeFixture writes the canonical source, including blank lines.
    let written = std::fs::read_to_string(after.root.join("app.spx")).unwrap();
    let line = found["changes"][0]["line"].as_u64().unwrap() as usize;
    assert_eq!(
        written.lines().nth(line - 1),
        Some(r#"@id("decimal.command.show")"#)
    );
    let (code, found) = compare(&["--only", "decimal.tests.test_show"]);
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(found["outside"], 1);
    assert_eq!(found["changes"].as_array().unwrap().len(), 1);
}

#[test]
fn edit_scope_reads_the_local_name_of_an_import_as_its_id() {
    let before = calculator_project::calculator("scope-import-before");
    let after = calculator_project::calculator("scope-import-after");
    let core = after.join("src/core.spx");
    let text = std::fs::read_to_string(&core).unwrap();
    let compare = |text: &str| {
        std::fs::write(&core, text).unwrap();
        let other = after.to_str().unwrap();
        let output = cli(
            &before,
            &[
                "test",
                ".",
                "--against",
                other,
                "--only",
                "calculator.subtract",
                "--json",
            ],
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        (output.status.code(), report)
    };
    // The callers import the renamed function as `add` and did not change.
    let renamed = text.replace("fn add(", "fn sum(");
    let (code, found) = compare(&renamed);
    assert_eq!(code, Some(0), "{found}");
    assert_eq!(found["changes"], json!([]));
    let (code, found) = compare(&renamed.replace("    left + right\n", "    right + left\n"));
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(found["outside"], 1);
    assert_eq!(found["changes"][0]["stable_id"], "calculator.add");
}

#[test]
fn edit_scope_refuses_options_it_cannot_follow() {
    let refused: [&[&str]; 4] = [
        &[
            "--only",
            "app.main",
            "--allow",
            "app.test_ann:1:stdout_write:added",
        ],
        &["--only", "app.main", "--max-steps", "5"],
        &["--only"],
        &["--only-file", "absent.txt"],
    ];
    for more in refused {
        let (code, text) = scope(BEFORE, BEFORE, more);
        assert_eq!(code, Some(2), "{more:?}: {text}");
        assert!(text.contains("--only <stable-id>"), "{text}");
    }
}
