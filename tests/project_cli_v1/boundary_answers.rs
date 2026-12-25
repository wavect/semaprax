//! `semaprax test <file> --boundary-answers` (docs/PROJECT-TEST-CASES-V1.md,
//! "Boundary answers").
use super::*;
use serde_json::Value;

const SOURCE: &str = r#"module app.main;

permit { fs.read, process.args.read, process.environment.read, process.stdin.read, process.stdout.write }

@id("app.main")
fn main() -> i64
{
    0
}

@id("app.test_size")
@given_file("in.txt", "hello")
@given_stdin("typed", "other")
@given_args("--flag")
@given_env("ZED", "last")
@expect_stdout("not what a boundary run prints")
fn test_size() -> i64
    uses { fs.read, process.args.read, process.environment.read, process.stdin.read, process.stdout.write }
{
    let path = "in.txt";
    let text: string = file_read_text(string_as_str(path));
    let input = stdin_read();
    let typed: string = string_from_utf8(bytes_as_slice(input));
    let flag: string = string_from_str(arg_utf8(0usize));
    let value: string = string_from_str(env_value_utf8(0usize));
    println(flag);
    string_len(text) + string_len(typed) + string_len(value)
}

@id("app.test_ratio")
@given_file("in.txt", "hello")
fn test_ratio() -> i64
    uses { fs.read }
{
    let path = "in.txt";
    let text: string = file_read_text(string_as_str(path));
    100 / string_len(text) - 20
}
"#;

fn run(text: &str, more: &[&str]) -> (Option<i32>, String, String) {
    let fixture = temp_dir::TempDir::new_canonical("boundary-answers");
    std::fs::write(fixture.join("case.spx"), text).unwrap();
    // The declared file is missing in one run, and a real one never answers.
    std::fs::write(fixture.join("in.txt"), "a real file").unwrap();
    let output = cli(&fixture, &[&["test", "case.spx"], more].concat());
    (
        output.status.code(),
        stdout(&output).to_owned(),
        stderr(&output).to_owned(),
    )
}

fn report(text: &str) -> (Option<i32>, Value) {
    let (code, shown, errors) = run(text, &["--boundary-answers", "--json"]);
    let report =
        serde_json::from_str(&shown).unwrap_or_else(|error| panic!("{error}: {shown}{errors}"));
    (code, report)
}

#[test]
fn boundary_answers_replace_one_input_at_a_time() {
    let (code, found) = report(SOURCE);
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(found["schema"], "semaprax.boundary-answers.v1");
    assert_eq!(found["passed"], false);
    let rows: Vec<String> = found["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let text = |name: &str| row[name].as_str().unwrap().to_owned();
            format!(
                "{} {} {} {} {}: {}",
                text("stable_id"),
                text("input"),
                text("answer"),
                row["bytes"],
                text("ending"),
                text("detail")
            )
        })
        .collect();
    let status =
        |domain: &str, code: u32| format!("failed with `semaprax.{domain}.v1` status {code}");
    // stdin, arguments and environment share 65,536 bytes. The value of a run
    // is the size of the file, stdin and variable it got.
    let expected = [
        "app.test_size file in.txt empty 0 returned: returned 9".to_owned(),
        "app.test_size file in.txt largest 65536 returned: returned 65545".to_owned(),
        format!(
            "app.test_size file in.txt missing 0 refused: {}",
            status("filesystem", 2)
        ),
        format!(
            "app.test_size file in.txt invalid_utf8 6 refused: {}",
            status("text", 3)
        ),
        "app.test_size stdin empty 0 returned: returned 9".to_owned(),
        "app.test_size stdin largest 65523 returned: returned 65532".to_owned(),
        format!(
            "app.test_size stdin invalid_utf8 6 refused: {}",
            status("convert", 1)
        ),
        format!(
            "app.test_size arguments empty 0 failed: {}",
            status("command-input", 1)
        ),
        "app.test_size arguments largest 65520 returned: returned 14".to_owned(),
        format!(
            "app.test_size arguments invalid_utf8 7 refused: {}",
            status("command-input", 2)
        ),
        "app.test_size environment ZED empty 0 returned: returned 10".to_owned(),
        "app.test_size environment ZED largest 65522 returned: returned 65532".to_owned(),
        format!(
            "app.test_size environment ZED missing 0 failed: {}",
            status("environment-input", 1)
        ),
        format!(
            "app.test_ratio file in.txt empty 0 failed: {}",
            status("arithmetic", 4)
        ),
        "app.test_ratio file in.txt largest 65536 returned: returned -20".to_owned(),
        format!(
            "app.test_ratio file in.txt missing 0 refused: {}",
            status("filesystem", 2)
        ),
        format!(
            "app.test_ratio file in.txt invalid_utf8 6 refused: {}",
            status("text", 3)
        ),
    ];
    assert_eq!(rows, expected);
    assert_eq!(found["returned"], 8);
    assert_eq!(found["refused"], 6);
    assert_eq!(found["failed"], 3);

    // The text report shows where a failed run ended.
    let (code, shown, _) = run(SOURCE, &["--boundary-answers"]);
    assert_eq!(code, Some(1), "{shown}");
    for expected in [
        "boundary failed app.test_ratio, file in.txt empty (0 bytes): failed with `semaprax.arithmetic.v1` status 4\n",
        "100 / 0",
        "boundary answers: 8 returned, 6 refused, 3 failed\n",
    ] {
        assert!(shown.contains(expected), "{expected}: {shown}");
    }
}

#[test]
fn boundary_answers_pass_when_no_run_fails() {
    let (code, found) = report(&SOURCE.replace("100 / string_len(text) - 20", "string_len(text)"));
    assert_eq!(code, Some(1), "{found}");
    assert_eq!(found["failed"], 2);
    let sized = SOURCE.find("@id(\"app.test_size\")").unwrap();
    let ratio = SOURCE.find("@id(\"app.test_ratio\")").unwrap();
    let only = format!("{}{}", &SOURCE[..sized], &SOURCE[ratio..])
        .replace("100 / string_len(text) - 20", "string_len(text)");
    let (code, found) = report(&only);
    assert_eq!(code, Some(0), "{found}");
    assert_eq!(found["passed"], true);
    // The test's own result is judged only by its own run.
    let (code, _, shown) = run(&only, &[]);
    assert_eq!(code, Some(1), "{shown}");
}

/// The status alone does not make a refusal: a number out of range has the same
/// one as `string_from_utf8` on bytes that are not UTF-8.
#[test]
fn boundary_answers_tell_a_conversion_from_a_text_read() {
    let text = r#"module app.main;

permit { process.stdin.read }

@id("app.main")
fn main() -> i64
{
    0
}

@id("app.test_left")
@given_stdin("hell")
fn test_left() -> i64
    uses { process.stdin.read }
{
    let input = stdin_read();
    let size = i64_from_usize(byte_len(bytes_as_slice(input)));
    i64_from_usize(usize_from_i64(4 - size))
}
"#;
    let (code, found) = report(text);
    assert_eq!(code, Some(1), "{found}");
    let ending = |index: usize| {
        let row = &found["runs"][index];
        let text = |name: &str| row[name].as_str().unwrap().to_owned();
        (text("answer"), text("ending"), text("detail"))
    };
    let status = "failed with `semaprax.convert.v1` status 1".to_owned();
    assert_eq!(
        ending(2),
        ("invalid_utf8".to_owned(), "failed".to_owned(), status)
    );
    assert_eq!(found["refused"], 0, "{found}");
}

#[test]
fn boundary_answers_refuse_what_they_cannot_run() {
    let refused: [&[&str]; 6] = [
        &["--boundary-answers", "--target", "native"],
        &["--boundary-answers", "--summary"],
        &["--boundary-answers", "--max-bytes", "4096"],
        &["--boundary-answers", "--boundary-answers"],
        &["--boundary-answers", "--max-steps", "0"],
        &["--boundary-answers", "other.spx"],
    ];
    for more in refused {
        let (code, answered, shown) = run(SOURCE, more);
        assert_eq!(code, Some(2), "{more:?}: {shown}");
        assert!(answered.is_empty() && !shown.is_empty(), "{answered}");
    }
    // A budget too small for the test is a failed run, not a silent one.
    let (code, shown, _) = run(SOURCE, &["--boundary-answers", "--max-steps", "2"]);
    assert_eq!(code, Some(1), "{shown}");
    assert!(shown.contains("exceeded its step budget"), "{shown}");
    // Without a declared input there is nothing to replace.
    let bare = "module app.main;\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n\n@id(\"app.test_one\")\nfn test_one() -> i64\n{\n    0\n}\n";
    let (code, _, shown) = run(bare, &["--boundary-answers"]);
    assert_eq!(code, Some(1), "{shown}");
    assert!(shown.contains("no test here declares an input"), "{shown}");
}

/// A program does not pass `run` and exhaust its steps in `test`: the default
/// budget of a test grows with the answers it declares (#3036).
#[test]
fn the_steps_of_a_test_grow_with_its_declared_inputs() {
    let source = format!(
        r#"module app.main;

permit {{ fs.read, process.stdin.read }}

@id("app.main")
fn main() -> i64
{{
    0
}}

@id("app.test_stdin")
@given_stdin("{text}")
fn test_stdin() -> i64
    uses {{ process.stdin.read }}
{{
    let input = stdin_read();
    let text: string = string_from_utf8(bytes_as_slice(input));
    string_len(string_to_upper(text)) - 30000
}}

@id("app.test_file")
@given_file("in.txt", "{text}")
fn test_file() -> i64
    uses {{ fs.read }}
{{
    let path = "in.txt";
    let text: string = file_read_text(string_as_str(path));
    string_len(string_to_upper(text)) - 30000
}}
"#,
        text = "aZ-".repeat(10_000)
    );
    let (code, shown, errors) = run(&source, &[]);
    assert_eq!(code, Some(0), "{shown}{errors}");
    let (code, shown, errors) = run(&source, &["--max-steps", "1000000"]);
    assert_eq!(code, Some(1), "{shown}{errors}");
    assert_eq!(
        format!("{shown}{errors}")
            .matches("exceeded its step budget")
            .count(),
        2,
        "{shown}{errors}"
    );
}
