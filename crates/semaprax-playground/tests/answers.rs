//! The answers of the playground, on the host that builds it.

use semaprax_playground::answer;
use serde_json::{json, Value};

fn ask(request: Value) -> Value {
    serde_json::from_str(&answer(request.to_string().as_bytes())).expect("an answer is JSON")
}

fn run(source: &str) -> Value {
    ask(json!({ "command": "run", "source": source }))
}

#[test]
fn every_example_answers_as_the_command_line_does() {
    let hello = run(include_str!("../web/examples/hello.spx"));
    assert_eq!(
        hello["stdout"],
        "line 1: hello\nline 2: hello\nline 3: hello\n"
    );
    assert_eq!(
        (&hello["value"], &hello["exit"]),
        (&json!("0"), &Value::Null)
    );

    let contracts = run(include_str!("../web/examples/contracts.spx"));
    assert_eq!(
        (&contracts["ok"], &contracts["value"]),
        (&json!(true), &json!("75"))
    );

    let broken = run(include_str!("../web/examples/broken-contract.spx"));
    assert_eq!(broken["ok"], false);
    let failure = broken["failure"].as_str().unwrap();
    for part in [
        "status semaprax.contract.v1/1\n",
        "  contract: requires part <= total in app.percent\n",
        "  arguments: part = 50, total = 40\n",
        "  source: main.spx:7:14",
    ] {
        assert!(failure.contains(part), "{failure}");
    }

    assert_eq!(
        run(include_str!("../web/examples/shapes.spx"))["value"],
        "326"
    );

    let lines = ask(json!({
        "command": "run",
        "source": include_str!("../web/examples/matching-lines.spx"),
        "arguments": ["apple"],
        "stdin": "one apple\ntwo pears\nan apple pie\n",
    }));
    assert_eq!(
        lines["stdout"],
        "one apple\nan apple pie\n2 matching lines\n"
    );
    assert_eq!((&lines["value"], &lines["exit"]), (&Value::Null, &json!(0)));
}

#[test]
fn failed_command_reports_staged_output_without_publishing_it() {
    let source = r#"module app;

permit { process.stdout.write }

@id("app.positive")
fn positive(n: i64) -> i64
    requires n > 0
{
    n
}

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    println("ready");
    positive(0)
}
"#;
    let answer = run(source);
    assert_eq!(answer["ok"], false);
    assert_eq!(answer["stdout"], "");
    assert_eq!(answer["stderr"], "");
    let failure = answer["failure"].as_str().unwrap();
    assert!(failure.contains("status semaprax.contract.v1/1"), "{failure}");
    assert!(failure.contains("not published: 1 line (6 bytes)"), "{failure}");
}

#[test]
fn check_and_format_name_the_place_of_an_error() {
    let source = "module app;\n\nfn main() -> i64 {\n    missing\n}\n";
    for command in ["check", "run"] {
        let refused = ask(json!({ "command": command, "source": source }));
        assert_eq!(refused["ok"], false);
        let row = &refused["diagnostics"][0];
        assert_eq!(
            (&row["code"], &row["line"], &row["column"]),
            (&json!("SPX-T202"), &json!(4), &json!(5))
        );
    }
    let formatted =
        ask(json!({ "command": "fmt", "source": "module app;\nfn main()->i64{ 1 }\n" }));
    assert_eq!(formatted["ok"], true);
    let text = formatted["source"].as_str().unwrap();
    assert_eq!(
        ask(json!({ "command": "fmt", "source": text }))["source"],
        text
    );
}

#[test]
fn a_file_cannot_be_read_and_a_request_is_bounded() {
    let read = run("module app;\n\npermit { fs.read }\n\nfn main() -> i64\n    uses { fs.read }\n{\n    let path = \"etc/hosts\";\n    let text = file_read_text(string_as_str(path));\n    0\n}\n");
    let failure = read["failure"].as_str().unwrap_or_default();
    assert!(failure.contains("semaprax.filesystem.v1/6"), "{read}");
    let long = "x".repeat((256 << 10) + 1);
    assert!(ask(json!({ "command": "check", "source": long }))["refused"].is_string());
    assert!(ask(json!({ "command": "build", "source": "" }))["refused"].is_string());
    assert!(answer(b"no json").contains("refused"));
}
