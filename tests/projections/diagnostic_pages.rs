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
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text:?}");
        assert_eq!(
            lines[1],
            format!("hint: run `semaprax {} --help` for usage", args[0])
        );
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

fn cursor(page: &Value) -> String {
    format!(
        "{}:{}",
        page["report"].as_str().unwrap(),
        page["next"].as_u64().unwrap()
    )
}

#[test]
fn late_code_is_discoverable_without_hiding_global_failure() {
    let dir = TempDir::new("page-late");
    let file = dir.join("late.spx");
    let p = file.to_str().unwrap();
    let mut source = String::from("module many;\n// 👋\n");
    for i in 0..32 {
        source.push_str(&format!(
            "@id(\"many.f{i}\")\nfn f{i}() -> i64 {{ true }}\n"
        ));
    }
    source.push_str("@id(\"many.main\")\nfn main() -> i64 { lost }\n");
    std::fs::write(&file, &source).unwrap();
    let args = ["check", p, "--diagnostics", "4"];
    let result = cli(&args, 1);
    assert_eq!(result.stdout, cli(&args, 1).stdout);
    let first: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(first["total"], 33);
    assert_eq!(
        first["counts"],
        serde_json::json!({"SPX-T103":32,"SPX-T202":1})
    );
    assert_eq!(first["next"], 4);
    let token = cursor(&first);
    let second = json(&["check", p, "--diagnostics", "3", "--after", &token], 1);
    assert_eq!(second["offset"], 4);
    assert_eq!(second["next"], 7);
    assert_eq!(second["rows"][0][0], 4);
    let focus = json(&["check", p, "--diagnostics", "4", "--code", "SPX-T202"], 1);
    assert_eq!(focus["rows"][0][0], 32);
    assert_eq!(focus["counts"], first["counts"]);
    assert_eq!(focus["matched"], 1);
    assert!(focus["next"].is_null());
    let absent = json(&["check", p, "--diagnostics", "4", "--code", "SPX-P001"], 1);
    assert_eq!(absent["matched"], 0);
    assert!(absent["revision"].is_null());
    assert_eq!(absent["rows"], serde_json::json!([]));
    let after = |name: &str| json(&["check", name, "--diagnostics", "4", "--after", &token], 1);
    let copy = dir.join("copy.spx");
    std::fs::write(&copy, &source).unwrap();
    assert_eq!(after(copy.to_str().unwrap())["error"], "stale_report");
    assert_eq!(
        json(
            &[
                "check",
                p,
                "--diagnostics",
                "4",
                "--code",
                "SPX-T103",
                "--after",
                &token
            ],
            1
        )["error"],
        "stale_report"
    );
    let outside = format!("{}:33", first["report"].as_str().unwrap());
    assert_eq!(
        json(&["check", p, "--diagnostics", "4", "--after", &outside], 1)["error"],
        "invalid_offset"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), source);
    std::fs::write(&file, source.replace("👋", "🌍")).unwrap();
    assert_eq!(after(p)["error"], "stale_report");
}

#[test]
fn check_pages_cover_verified_parse_and_usage_boundaries() {
    let dir = TempDir::new("page-boundaries");
    let file = dir.join("hello.spx");
    let p = file.to_str().unwrap();
    let args = ["check", p, "--diagnostics", "1"];
    assert_eq!(json(&args, 1)["error"], "source_unreadable");
    for invalid in ["", "module demo; π"] {
        std::fs::write(&file, invalid).unwrap();
        let problem = json(&args, 1);
        assert!(problem["revision"].is_null());
        assert_eq!(problem["total"], 1);
        let full = json(&["check", p, "--json"], 1);
        let row = &problem["rows"][0];
        assert_eq!(
            problem["strings"][row[1].as_u64().unwrap() as usize],
            full["code"]
        );
    }
    std::fs::write(
        &file,
        "module demo;\n@id(\"app.main\")\nfn main() -> i64 { 42 }\n",
    )
    .unwrap();
    let ok = json(&args, 0);
    assert_eq!(ok["revision"], json(&["check", p, "--json"], 0)["revision"]);
    assert_eq!(ok["rows"], serde_json::json!([]));
    assert_eq!(ok["total"], 0);
    for tail in [
        vec![],
        vec!["0"],
        vec!["01"],
        vec!["129"],
        vec!["1", "--json"],
        vec!["2", "--after", "bad"],
        vec!["2", "--code", "bad"],
        vec!["1", "--code", "SPX-T103", "--code", "SPX-T103"],
    ] {
        let mut call = vec!["check", p, "--diagnostics"];
        call.extend(tail);
        assert!(cli(&call, 2).stdout.is_empty());
    }
    for input in ["semaprax.toml", dir.to_str().unwrap()] {
        assert!(cli(&["check", input, "--diagnostics", "5"], 2)
            .stdout
            .is_empty());
    }
}
