//! Human status fields and compact diagnostic retrieval through the actual CLI.
use crate::temp_dir::TempDir;
use serde_json::Value;
use std::process::{Command, Output};

fn cli(args: &[&str], expected: i32) -> Output {
    let result = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(expected), "{args:?} {result:?}");
    result
}

fn json(args: &[&str], expected: i32) -> Value {
    let result = cli(args, expected);
    assert!(result.stderr.is_empty(), "{result:?}");
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn hostile_options_remain_one_line() {
    for args in [
        vec!["check", "--invalid\n\t\u{202e}π"],
        vec!["build", "demo.spx", "--invalid\n\t\u{202e}π"],
        vec![
            "build",
            "demo.spx",
            "--target",
            "invalid\n\t\u{202e}π",
            "-o",
            "out",
        ],
    ] {
        let result = cli(&args, 2);
        let text = String::from_utf8(result.stderr).unwrap();
        assert_eq!(text.lines().count(), 1, "{text:?}");
        assert!(text.contains(r"invalid\n\t\u{202e}π"), "{text:?}");
    }
}

#[cfg(unix)]
#[test]
fn successful_check_and_build_escape_only_terminal_fields() {
    let root = TempDir::new("status-fields");
    let file = root.join("in\n\t\u{202e}π.spx");
    let p = file.to_str().unwrap();
    let source = "module sample;\n@id(\"app.main\")\nfn main() -> i64 { 42 }\n";
    std::fs::write(&file, source).unwrap();
    let verified = String::from_utf8(cli(&["check", p], 0).stdout).unwrap();
    assert_eq!(verified.lines().count(), 1);
    assert!(verified.contains(r"in\n\t\u{202e}π.spx"));
    assert_eq!(json(&["check", p, "--json"], 0)["path"], p);
    for human in [true, false] {
        let output = root.join(format!("out\n\t\u{202e}π-{human}"));
        let out = output.to_str().unwrap();
        let mut args = vec!["build", p, "--target", "wasm", "-o", out];
        if human {
            let text = String::from_utf8(cli(&args, 0).stdout).unwrap();
            assert_eq!(text.lines().count(), 1);
            assert!(text.contains(r"out\n\t\u{202e}π-true"), "{text:?}");
        } else {
            args.push("--json");
            assert_eq!(json(&args, 0)["output"], out);
        }
        assert!(output.join("app.wasm").is_file());
    }
    assert_eq!(std::fs::read_to_string(file).unwrap(), source);
}
