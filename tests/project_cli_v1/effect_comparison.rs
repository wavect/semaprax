//! `semaprax test <file> --against <file>` (docs/PROJECT-TEST-CASES-V1.md,
//! "Compare two versions").
use super::native_test::{NativeFixture, MANIFEST};
use super::*;
use serde_json::{json, Value};

const HELLO: &str = "    let hello = \"hello \";\n    let greeted = stdout_append(str_as_bytes(string_as_str(hello)));\n";
const ECHO: &str = "    let echoed = stdout_append(bytes_as_slice(input));\n";
/// The second version prints only an empty input, so only that run agrees.
const ECHO_NOTHING: &str = "    let echoed = if byte_len(bytes_as_slice(input)) == 0usize { \
                            stdout_append(bytes_as_slice(input)) } else { 0usize };\n";
const ANN: &str = "app.test_ann";

/// A program whose tests each run `greet` on the given standard input.
fn source(body: &str, tests: &[(&str, &str)]) -> String {
    let mut text = format!(
        "module app.main;\n\npermit {{ process.stdin.read, process.stdout.write }}\n\n\
         @id(\"app.main\")\nfn main() -> i64\n{{\n    0\n}}\n\n\
         @id(\"app.greet\")\nfn greet() -> i64\n    \
         uses {{ process.stdin.read, process.stdout.write }}\n{{\n    \
         let input = stdin_read();\n{body}    0\n}}\n"
    );
    for (name, stdin) in tests {
        text.push_str(&format!(
            "\n@id(\"app.test_{name}\")\n@given_stdin(\"{stdin}\")\nfn test_{name}() -> i64\n    \
             uses {{ process.stdin.read, process.stdout.write }}\n{{\n    greet()\n}}\n"
        ));
    }
    text
}

fn against(before: &str, after: &str, more: &[&str]) -> (Option<i32>, String) {
    let fixture = temp_dir::TempDir::new_canonical("effect-comparison");
    std::fs::write(fixture.join("before.spx"), before).unwrap();
    std::fs::write(fixture.join("after.spx"), after).unwrap();
    let arguments = [&["test", "before.spx", "--against", "after.spx"], more].concat();
    let output = cli(&fixture, &arguments);
    let text = format!("{}{}", stdout(&output), stderr(&output));
    (output.status.code(), text)
}

fn report(before: &str, after: &str, more: &[&str]) -> (Option<i32>, Value) {
    let (code, text) = against(before, after, &[&["--json"], more].concat());
    let report = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{error}: {text}"));
    (code, report)
}

#[test]
fn effect_comparison_counts_agreeing_and_differing_cases_with_a_witness() {
    let tests = [("ann", "Ann"), ("empty", "")];
    let before = source(&format!("{HELLO}{ECHO}"), &tests);
    let (code, same) = report(&before, &before, &[]);
    assert_eq!(code, Some(0), "{same}");
    assert_eq!(same["schema"], "semaprax.effect-comparison.v1");
    assert_eq!(
        same["cases"][0],
        json!({ "stable_id": ANN, "status": "agrees", "calls": 3, "allowed": 0 })
    );

    // The second version prints only an empty input, so one case differs.
    let after = source(&format!("{HELLO}{ECHO_NOTHING}"), &tests);
    let (code, text) = against(&before, &after, &[]);
    assert_eq!(code, Some(1), "{text}");
    for expected in [
        "differs app.test_ann:\n",
        "before, call 3: stdout_write(\"Ann\")",
        "after, call 3: returned 0",
        "if intended: --allow 'app.test_ann:3:stdout_write:removed'",
        "agrees app.test_empty: 3 calls",
        "1 of 2 cases agree",
    ] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
}

#[test]
fn effect_comparison_reports_another_order_until_exceptions_name_it() {
    let tests = [("ann", "Ann")];
    let before = source(&format!("{HELLO}{ECHO}"), &tests);
    let after = source(&format!("{ECHO}{HELLO}"), &tests);
    // Each run names the exception that the next one needs.
    let mut allowed: Vec<String> = Vec::new();
    for expected in [
        "app.test_ann:2:stdout_write:added",
        "app.test_ann:3:stdout_write:removed",
    ] {
        let more: Vec<&str> = allowed
            .iter()
            .flat_map(|text| ["--allow", text.as_str()])
            .collect();
        let (code, found) = report(&before, &after, &more);
        assert_eq!(code, Some(1), "{found}");
        assert_eq!(found["cases"][0]["status"], "differs");
        assert_eq!(found["cases"][0]["allow"], json!([expected]), "{found}");
        allowed.push(expected.to_owned());
    }
    let mut more: Vec<&str> = allowed
        .iter()
        .flat_map(|text| ["--allow", text.as_str()])
        .collect();
    let (code, found) = report(&before, &after, &more);
    assert_eq!(code, Some(0), "{found}");
    assert_eq!(found["cases"][0]["allowed"], 2);

    let unused = "app.test_ann:1:stdin_read:removed";
    more.extend(["--allow", unused]);
    let (code, found) = report(&before, &after, &more);
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(found["cases"][0]["status"], "agrees");
    assert_eq!(found["unused_exceptions"], json!([unused]));
}

#[test]
fn effect_comparison_never_passes_a_case_it_could_not_compare() {
    let tests = [("ann", "Ann")];
    let before = source(ECHO, &tests);
    let incomplete = |after: &str, more: &[&str], reason: &str| {
        let (code, found) = report(&before, after, more);
        assert_eq!(code, Some(1), "{found}");
        assert_eq!(found["passed"], false);
        assert_eq!(found["cases"][0]["status"], "incomplete", "{found}");
        let given = found["cases"][0]["reason"].as_str().unwrap();
        assert!(given.contains(reason), "{given}");
        found
    };
    incomplete(&source(ECHO, &[("ann", "Bob")]), &[], "other inputs");
    let renamed = incomplete(&source(ECHO, &[("bob", "Ann")]), &[], "no such test");
    assert_eq!(renamed["only_after"], json!(["app.test_bob"]));
    incomplete(&before, &["--max-steps", "3"], "step budget");
}

/// Each combination of several answers is one case, and an exception names it.
#[test]
fn effect_comparison_runs_every_declared_answer() {
    let several = |body: &str| {
        source(body, &[("ann", "Ann")])
            .replace("@given_stdin(\"Ann\")", "@given_stdin(\"\", \"Ann\")")
    };
    let before = several(&format!("{HELLO}{ECHO}"));
    let (code, same) = report(&before, &before, &[]);
    assert_eq!(code, Some(0), "{same}");
    assert_eq!(same["cases"].as_array().unwrap().len(), 2, "{same}");

    let after = several(HELLO);
    let (code, found) = report(&before, &after, &[]);
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(found["cases"][1]["stable_id"], ANN);
    assert_eq!(found["cases"][1]["run"], 2);
    let second = "app.test_ann#2:3:stdout_write:removed";
    assert_eq!(found["cases"][1]["allow"], json!([second]));
    let first = "app.test_ann#1:3:stdout_write:removed";
    let (code, found) = report(&before, &after, &["--allow", first]);
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(found["cases"][0]["status"], "agrees");
    assert_eq!(found["cases"][1]["status"], "differs");
    let (code, found) = report(&before, &after, &["--allow", first, "--allow", second]);
    assert_eq!(code, Some(0), "{found}");

    // An answer that only one version declares is never compared in silence.
    let single = source(&format!("{HELLO}{ECHO}"), &[("ann", "Ann")]);
    let (code, found) = report(&before, &single, &[]);
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(found["cases"][0]["status"], "incomplete");
    assert_eq!(found["cases"][1]["status"], "agrees");
    let (_, found) = report(&single, &before, &[]);
    assert_eq!(found["only_after"], json!([ANN]));
}

#[test]
fn effect_comparison_rejects_an_ambiguous_run_selector() {
    let program = |body: &str| {
        source(body, &[("ann", "Ann"), ("literal", "Z")])
            .replace("@given_stdin(\"Ann\")", "@given_stdin(\"\", \"Ann\")")
            .replace("app.test_literal", "app.test_ann#1")
    };
    let before = program(&format!("{HELLO}{ECHO}"));
    let after = program(HELLO);
    let first = "app.test_ann#1:3:stdout_write:removed";
    let second = "app.test_ann#2:3:stdout_write:removed";
    // Without a selector each of the three differences can still be inspected.
    let (code, found) = report(&before, &after, &[]);
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(found["counts"]["differs"], 3);
    assert_eq!(found["cases"][0]["stable_id"], ANN);
    assert_eq!(found["cases"][0]["run"], 1);
    assert_eq!(found["cases"][2]["stable_id"], "app.test_ann#1");
    assert!(found["cases"][2].get("run").is_none());
    for more in [
        &["--json", "--allow", first, "--allow", second][..],
        &["--as-test", "app.test_ann#1"][..],
    ] {
        let (code, text) = against(&before, &after, more);
        assert_eq!(code, Some(2), "{text}");
        assert!(text.contains("ambiguous test selector"), "{text}");
        assert!(text.contains("app.test_ann#1"), "{text}");
    }
    // A selector for the other run remains usable in this same file.
    let (code, found) = report(&before, &after, &["--allow", second]);
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(found["counts"]["differs"], 2);
    assert_eq!(found["cases"][1]["allowed"], 1);
}

#[test]
fn effect_comparison_selects_a_literal_numbered_identity() {
    let program = |body: &str| {
        source(body, &[("literal", "Z")]).replace("app.test_literal", "app.test_ann#1")
    };
    let before = program(&format!("{HELLO}{ECHO}"));
    let after = program(HELLO);
    let waiver = "app.test_ann#1:3:stdout_write:removed";
    let (code, found) = report(&before, &after, &["--allow", waiver]);
    assert_eq!(code, Some(0), "{found}");
    assert_eq!(found["cases"][0]["allowed"], 1);
    let (code, case) = against(&before, &after, &["--as-test", "app.test_ann#1"]);
    assert_eq!(code, Some(0), "{case}");
    assert!(case.contains("test_literal()"), "{case}");
    assert!(case.contains("@expect_stdout(\"hello Z\")"), "{case}");
}

/// Both features read one list, which has each file call under its own name and
/// also one that is refused before it reaches the declared files.
#[test]
fn effect_comparison_lists_file_calls_by_name() {
    let source = |first: &str, second: &str| {
        format!(
            "module app.main;\n\npermit {{ fs.read }}\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n    0\n}}\n\n\
             @id(\"app.test_read\")\n@given_file(\"a.txt\", \"x\")\n@given_file(\"b.txt\", \"y\")\n\
             fn test_read() -> i64\n    uses {{ fs.read }}\n{{\n    let first = \"{first}\";\n    let second = \"{second}\";\n    \
             let one: string = file_read_text(string_as_str(first));\n    \
             let two: string = file_read_text(string_as_str(second));\n    \
             string_len(one) + string_len(two)\n}}\n"
        )
    };
    let before = source("a.txt", "b.txt");
    let (code, found) = report(&before, &before, &[]);
    assert_eq!(code, Some(0), "{found}");
    assert_eq!(found["cases"][0]["calls"], 2);
    let (code, found) = report(&before, &source("b.txt", "a.txt"), &[]);
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(
        found["cases"][0]["before"]["call"],
        "file_read_text(\"a.txt\")"
    );
    assert_eq!(
        found["cases"][0]["after"]["call"],
        "file_read_text(\"b.txt\")"
    );
    let (code, found) = report(&before, &source("a.txt", "../b.txt"), &[]);
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(
        found["cases"][0]["after"]["call"],
        "file_read_text(\"../b.txt\")"
    );
}

pub(super) const PROJECT_APP: &str = r#"module decimal.command;
permit { fs.read, process.args.read, process.stderr.write, process.stdout.write }
@id("decimal.command.show")
fn show() -> bool uses { fs.read, process.args.read, process.stdout.write }
{
    let path = arg_utf8(0usize);
    let text = file_read_text(path);
    let view = string_as_str(text);
    stdout_write(str_as_bytes(view)) > 0usize
}
@id("decimal.command.main")
fn main() -> i64 uses { fs.read, process.args.read, process.stderr.write, process.stdout.write }
{
    if args_len() == 1usize {
        if show() { 0 } else { 1 }
    } else {
        let usage = "nothing";
        let view = string_as_str(usage);
        let ignored = stderr_write(str_as_bytes(view));
        1
    }
}
"#;
pub(super) const PROJECT_TESTS: &str = r#"module decimal.tests;
use function @id("decimal.command.show") from decimal.command as show;
permit { fs.read, process.args.read, process.stdout.write }
@id("decimal.tests.main") fn main() -> i64 { 0 }
@id("decimal.tests.test_show")
@given_args("app.spx")
@given_file("app.spx", "declared")
fn test_show() -> i64 uses { fs.read, process.args.read, process.stdout.write } { if show() { 0 } else { 1 } }
"#;

/// Two directories hold two versions of one Project. The changed function is
/// in another module than its test.
#[test]
fn effect_comparison_takes_two_projects() {
    let manifest = MANIFEST.replace("[dependencies]\nstd.int.decimal = \"=0.1.0\"\n\n", "");
    let project =
        |label: &str, app: &str| NativeFixture::with_project(label, &manifest, app, PROJECT_TESTS);
    let before = project("against-before", PROJECT_APP);
    let same = project("against-same", PROJECT_APP);
    let after = project(
        "against-after",
        &PROJECT_APP.replace(
            "    let path = arg_utf8(0usize);\n",
            "    let count = args_len();\n    let path = arg_utf8(0usize);\n",
        ),
    );
    let compare = |other: &NativeFixture, more: &[&str]| {
        let other = other.root.to_str().unwrap();
        let output = before.cli(&[&["test", ".", "--against", other, "--json"], more].concat());
        let shown = format!("{}{}", stdout(&output), stderr(&output));
        let report: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{error}: {shown}"));
        (output.status.code(), report)
    };
    let (code, report) = compare(&same, &[]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(
        report["counts"],
        json!({ "agrees": 2, "differs": 0, "incomplete": 0 })
    );
    let (code, report) = compare(&after, &[]);
    assert_eq!(code, Some(1), "{report}");
    assert_eq!(report["counts"]["differs"], 1);
    let row = &report["cases"][1];
    assert_eq!(row["stable_id"], "decimal.tests.test_show");
    assert_eq!(row["before"]["operation"], "arg_utf8");
    assert_eq!(row["after"]["operation"], "args_len");
    let allowed = row["allow"][0].as_str().unwrap();
    assert_eq!(allowed, "decimal.tests.test_show:1:args_len:added");
    let (code, report) = compare(&after, &["--allow", allowed]);
    assert_eq!(code, Some(0), "{report}");

    // A Project and a single file have no tests to pair.
    let output = before.cli(&["test", ".", "--against", "app.spx"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("two Projects"));
}

#[test]
fn effect_comparison_refuses_options_it_cannot_follow() {
    let before = source(ECHO, &[("ann", "Ann")]);
    let refused: [&[&str]; 5] = [
        &["--allow", "app.test_ann:0:stdout_write:added"],
        &["--allow", "app.test_ann:1:stdout_write:moved"],
        &["--allow", "app.test_ann:2:result:removed"],
        &["--target", "native"],
        &["--max-steps", "0"],
    ];
    for more in refused {
        let (code, text) = against(&before, &before, more);
        assert_eq!(code, Some(2), "{more:?}: {text}");
        assert!(text.contains("--against <after.spx|project>"), "{text}");
    }
}

/// The printed case passes in the first version and fails in the second.
#[test]
fn effect_comparison_prints_a_difference_as_a_test() {
    let several = |body: &str| {
        source(body, &[("ann", "Ann")])
            .replace("@given_stdin(\"Ann\")", "@given_stdin(\"\", \"Ann\")")
    };
    let before = several(&format!("{HELLO}{ECHO}"));
    let after = several(&format!("{HELLO}{ECHO_NOTHING}"));
    let (code, text) = against(&before, &after, &[]);
    assert_eq!(code, Some(1), "{text}");
    let hint = "keep a difference as a test: add --as-test 'app.test_ann#2'\n";
    assert!(text.ends_with(hint), "{text}");

    let (code, case) = against(&before, &after, &["--as-test", "app.test_ann#2"]);
    assert_eq!(code, Some(0), "{case}");
    assert_eq!(
        case,
        "@id(\"app.test_ann_witness\")\n@given_stdin(\"Ann\")\n@expect_stdout(\"hello Ann\")\n\
         fn test_ann_witness() -> i64\n    uses { process.stdin.read, process.stdout.write }\n\
         {\n    test_ann()\n}\n"
    );
    let test = |source: &str| {
        let fixture = temp_dir::TempDir::new_canonical("effect-witness");
        std::fs::write(fixture.join("kept.spx"), format!("{source}\n{case}")).unwrap();
        cli(&fixture, &["test", "kept.spx"]).status.code()
    };
    assert_eq!((test(&before), test(&after)), (Some(0), Some(1)));

    // The first run agrees, so there is nothing to keep, and names are checked.
    let (code, text) = against(&before, &after, &["--as-test", "app.test_ann#1"]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("the versions agree"), "{text}");
    for (more, status, message) in [
        (&["--as-test", "app.test_bob"][..], 1, "no run 1 of a test"),
        (
            &["--as-test", "app.test_ann#2", "--name", "test_ann"][..],
            1,
            "already has a function `test_ann`",
        ),
        (
            &["--as-test", "app.test_ann#2", "--json"][..],
            2,
            "does not go with",
        ),
        (&["--as-test"][..], 2, "requires a value"),
    ] {
        let (code, text) = against(&before, &after, more);
        assert_eq!(code, Some(status), "{text}");
        assert!(text.contains(message), "{text}");
    }
}

/// Two reads in another order give the same output; the order is stated.
#[test]
fn effect_comparison_keeps_another_order_of_reads_as_a_test() {
    let source = |first: &str, second: &str| {
        format!(
            "module app.main;\n\npermit {{ fs.read }}\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n    0\n}}\n\n\
             @id(\"app.test_both\")\n@given_file(\"a\", \"1\")\n@given_file(\"b\", \"2\")\nfn test_both() -> i64\n    \
             uses {{ fs.read }}\n{{\n    let one = \"{first}\";\n    let first = file_read_text(string_as_str(one));\n    \
             let two = \"{second}\";\n    let second = file_read_text(string_as_str(two));\n    7\n}}\n"
        )
    };
    let (before, after) = (source("a", "b"), source("b", "a"));
    let more = ["--as-test", "app.test_both", "--name", "test_a_first"];
    let (code, case) = against(&before, &after, &more);
    assert_eq!(code, Some(0), "{case}");
    for expected in [
        "@id(\"app.test_a_first\")\n",
        "@expect_followed_by(\"file_read_text a\", \"file_read_text b\")\n",
        "    if test_both() == 7 { 0 } else { 1 }\n",
    ] {
        assert!(case.contains(expected), "{case}");
    }
}
