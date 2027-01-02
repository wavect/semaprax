//! An ordinary contract trace names the internal-strings trace only when that
//! route admits the same selection.

use std::path::Path;
use std::process::{Command, Output};

const TRACE_SCHEMA: &str = "semaprax.contract-trace.internal-strings.v1";
const TRACED: &str = r#"module data;
@id("data.count") fn count(t: string) -> i64 ensures result == 2 { string_len(t) }
@id("app.main") fn main() -> i64 { count("é") }
"#;

fn cli(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(root)
        .args(arguments)
        .output()
        .unwrap()
}

fn refusal(root: &Path, arguments: &[&str]) -> String {
    let output = cli(root, arguments);
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(output.stdout.is_empty(), "no other evaluator may run");
    assert!(stderr.contains("SPX-F102"), "{stderr}");
    stderr
}

#[test]
fn owned_string_trace_refusal_names_a_command_that_runs() {
    let root = crate::temp_dir::TempDir::new("trace-guidance");
    // The space and the quote check that the command can be pasted.
    let file = "it's sample.spx";
    let quoted = r"'it'\''s sample.spx'";
    let selected = [file, "--function", "app.main", "--contract-trace"];
    let failing = TRACED.replace("result == 2", "result == 3");
    for (source, code, kind) in [(TRACED, 0, "returned"), (failing.as_str(), 1, "failed")] {
        std::fs::write(root.join(file), source).unwrap();
        let stderr = refusal(&root, &[&["interpret"][..], &selected].concat());
        assert!(stderr.contains("unsupported_callee"), "{stderr}");
        assert!(stderr.contains("function `count`"), "{stderr}");
        assert!(stderr.contains(TRACE_SCHEMA), "{stderr}");
        assert!(!stderr.contains("--native"), "{stderr}");
        assert!(
            stderr.contains(&format!(
                "`semaprax interpret-strings {quoted} --function app.main --contract-trace`"
            )),
            "{stderr}"
        );

        let traced = cli(&root, &[&["interpret-strings"][..], &selected].concat());
        assert_eq!(traced.status.code(), Some(code), "{traced:?}");
        let report: serde_json::Value = serde_json::from_slice(&traced.stdout).unwrap();
        assert_eq!(report["schema"], TRACE_SCHEMA);
        assert_eq!(report["outcome"]["kind"], kind);
        assert_eq!(report["events"][0]["function"], "data.count");
        assert_eq!(report["events"][0]["phase"], "ensures");
        if kind == "returned" {
            assert_eq!(report["outcome"]["value"], 2);
            assert_eq!(report["events"][0]["outcome"], "passed");
        } else {
            assert_eq!(
                report["outcome"]["status"]["domain_id"],
                "semaprax.contract.v1"
            );
            assert_eq!(report["events"][0]["outcome"], "failed");
        }
    }

    // An explicit output bound stays in the command.
    let bounded = [&["interpret"][..], &selected, &["--max-bytes", "8192"]].concat();
    assert!(refusal(&root, &bounded).contains("--contract-trace --max-bytes 8192`"));
}

#[test]
fn unrelated_refusals_keep_their_own_guidance() {
    let root = crate::temp_dir::TempDir::new("trace-guidance-unrelated");
    let without_id = TRACED.replace("@id(\"data.count\") ", "");
    // An owned string callee is present, but the other trace refuses this too.
    let mixed = r#"module data;
@id("data.count") fn count(t: string) -> i64 { string_len(t) }
fn plain(v: i64) -> i64 { v }
@id("app.main") fn main() -> i64 { count("é") + plain(1) }
"#;
    for (source, command, function, traced, expected) in [
        (TRACED, "interpret", "data.count", true, "--native"),
        (without_id.as_str(), "interpret", "app.main", true, "@id("),
        (mixed, "interpret", "app.main", true, "SPX-F102"),
        (mixed, "interpret-strings", "app.main", true, "@id("),
        // The suggestion belongs to the trace, not to ordinary interpretation.
        (TRACED, "interpret", "app.main", false, "--native"),
    ] {
        std::fs::write(root.join("sample.spx"), source).unwrap();
        let mut arguments = vec![command, "sample.spx", "--function", function];
        if traced {
            arguments.push("--contract-trace");
        }
        let stderr = refusal(&root, &arguments);
        assert!(stderr.contains(expected), "{stderr}");
        assert!(!stderr.contains("interpret-strings"), "{stderr}");
        assert!(!stderr.contains(TRACE_SCHEMA), "{stderr}");
    }
}
