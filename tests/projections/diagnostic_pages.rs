//! Human status fields and compact diagnostic retrieval through the actual CLI.
use crate::temp_dir::TempDir;
use serde_json::Value;
use std::process::{Command, Output};

#[path = "diagnostic_pages/edit_summary.rs"]
mod edit_summary;
#[path = "diagnostic_pages/refutations.rs"]
mod refutations;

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

// Expand each wire row into the same six diagnostic fields and full-report
// ordinal. This is intentionally independent of the run producer.
fn expanded_diagnostic_rows(page: &Value) -> Vec<Value> {
    let strings = page["strings"].as_array().unwrap();
    let resolve = |value: &Value| {
        if value.is_null() {
            Value::Null
        } else {
            strings[value.as_u64().unwrap() as usize].clone()
        }
    };
    let mut expanded = Vec::new();
    for row in page["rows"].as_array().unwrap() {
        let fields = row.as_array().unwrap();
        assert!(fields.len() == 7 || fields.len() == 9);
        let count = if fields.len() == 9 {
            let count = fields[7].as_u64().unwrap();
            assert!(count >= 3);
            count
        } else {
            1
        };
        let initial_location = fields[5].as_array();
        let delta = if fields.len() == 9 && initial_location.is_some() {
            let value = fields[8].as_array().unwrap();
            assert_eq!(value.len(), 4);
            Some(value)
        } else {
            if fields.len() == 9 {
                assert!(fields[8].is_null());
            }
            None
        };
        for occurrence in 0..count {
            let location = if let Some(base) = initial_location {
                assert_eq!(base.len(), 4);
                Value::Array(
                    base.iter()
                        .enumerate()
                        .map(|(index, initial)| {
                            let initial = initial.as_i64().unwrap();
                            let increment =
                                delta.map_or(0, |values| values[index].as_i64().unwrap());
                            serde_json::json!(initial + increment * occurrence as i64)
                        })
                        .collect(),
                )
            } else {
                Value::Null
            };
            let message = if let Some(series) = fields[3].as_array() {
                assert_eq!(series.len(), 3);
                let before = resolve(&series[0]);
                let after = resolve(&series[2]);
                let number = series[1].as_u64().unwrap() + occurrence;
                Value::String(format!(
                    "{}{number}{}",
                    before.as_str().unwrap(),
                    after.as_str().unwrap()
                ))
            } else {
                resolve(&fields[3])
            };
            expanded.push(serde_json::json!([
                fields[0].as_u64().unwrap() + occurrence,
                resolve(&fields[1]),
                fields[2],
                message,
                resolve(&fields[4]),
                location,
                resolve(&fields[6])
            ]));
        }
    }
    expanded
}

#[test]
fn runs_reconstruct_dense_diagnostics_and_refuse_cross_mode_cursors() {
    let dir = TempDir::new("diagnostic-runs");
    let file = dir.join("many.spx");
    let path = file.to_str().unwrap();
    let repeated = std::iter::repeat_n("lost", 24)
        .collect::<Vec<_>>()
        .join(" + ");
    let source =
        format!("module many;\n@id(\"many.main\")\nfn main() -> i64 {{ {repeated} + wrong }}\n");
    std::fs::write(&file, &source).unwrap();
    let numeric = json(&["check", path, "--diagnostics", "128"], 1);
    let runs = json(&["check", path, "--diagnostics", "runs"], 1);
    assert_eq!(runs["schema"], "semaprax.check-runs.v1");
    assert_eq!(runs["total"], numeric["total"]);
    assert_eq!(runs["counts"], numeric["counts"]);
    assert_eq!(runs["matched"], numeric["matched"]);
    assert!(runs["next"].is_null());
    assert_eq!(
        expanded_diagnostic_rows(&runs),
        expanded_diagnostic_rows(&numeric)
    );
    assert!(runs["rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row.as_array().unwrap().len() == 9));
    assert_eq!(
        cli(&["check", path, "--diagnostics", "runs"], 1).stdout,
        cli(&["check", path, "--diagnostics", "runs"], 1).stdout
    );

    let focused = json(
        &["check", path, "--diagnostics", "runs", "--code", "SPX-T202"],
        1,
    );
    let ordinary_focused = json(
        &["check", path, "--diagnostics", "128", "--code", "SPX-T202"],
        1,
    );
    assert_eq!(
        expanded_diagnostic_rows(&focused),
        expanded_diagnostic_rows(&ordinary_focused)
    );
    assert_eq!(focused["counts"], runs["counts"]);
    let absent = json(
        &["check", path, "--diagnostics", "runs", "--code", "SPX-P001"],
        1,
    );
    assert_eq!(absent["rows"], serde_json::json!([]));
    assert_eq!(absent["matched"], 0);
    assert!(absent["revision"].is_null());

    let numeric_first = json(&["check", path, "--diagnostics", "4"], 1);
    let numeric_cursor = cursor(&numeric_first);
    assert_eq!(
        json(
            &[
                "check",
                path,
                "--diagnostics",
                "runs",
                "--after",
                &numeric_cursor
            ],
            1
        )["error"],
        "stale_report"
    );
    let runs_cursor = format!("{}:1", runs["report"].as_str().unwrap());
    assert_eq!(
        json(
            &["check", path, "--diagnostics", "4", "--after", &runs_cursor],
            1
        )["error"],
        "stale_report"
    );
    assert!(cli(
        &[
            "check",
            path,
            "--diagnostics",
            "runs",
            "--after",
            &runs_cursor,
            "--code",
            "SPX-T202"
        ],
        2
    )
    .stdout
    .is_empty());
}

#[test]
fn runs_success_parse_and_usage_boundaries() {
    let dir = TempDir::new("diagnostic-runs-boundaries");
    let file = dir.join("demo.spx");
    let path = file.to_str().unwrap();
    std::fs::write(
        &file,
        "module demo;\n@id(\"demo.main\")\nfn main() -> i64 { 42 }\n",
    )
    .unwrap();
    let valid = json(&["check", path, "--diagnostics", "runs"], 0);
    assert_eq!(valid["schema"], "semaprax.check-runs.v1");
    assert_eq!(valid["total"], 0);
    assert_eq!(valid["rows"], serde_json::json!([]));
    assert_eq!(
        valid["revision"],
        json(&["check", path, "--json"], 0)["revision"]
    );
    for invalid in ["", "module demo; π"] {
        std::fs::write(&file, invalid).unwrap();
        let runs = json(&["check", path, "--diagnostics", "runs"], 1);
        let page = json(&["check", path, "--diagnostics", "1"], 1);
        assert!(runs["revision"].is_null());
        assert_eq!(
            expanded_diagnostic_rows(&runs),
            expanded_diagnostic_rows(&page)
        );
    }
    for tail in [
        vec!["--json"],
        vec!["--after", "bad"],
        vec!["--code", "bad"],
        vec!["--code", "SPX-T202", "--code", "SPX-T202"],
    ] {
        let mut args = vec!["check", path, "--diagnostics", "runs"];
        args.extend(tail);
        let refusal = cli(&args, 2);
        assert!(refusal.stdout.is_empty());
    }
    assert!(cli(&["check", "semaprax.toml", "--diagnostics", "runs"], 2)
        .stdout
        .is_empty());
    std::fs::remove_file(&file).unwrap();
    assert_eq!(
        json(&["check", path, "--diagnostics", "runs"], 1)["error"],
        "source_unreadable"
    );
}

#[test]
fn runs_preserve_numbered_names_and_reject_false_progressions() {
    let dir = TempDir::new("numbered");
    let file = dir.join("many.spx");
    let path = file.to_str().unwrap();
    for (names, expect) in [
        (vec!["f10", "f11", "f12", "f13"], true),
        (vec!["f07", "f08", "f09", "f10"], false),
        (vec!["f10", "f11", "f13", "f14"], false),
        (vec!["f10", "f11", "g12", "g13"], false),
        (vec!["f4294967294", "f4294967295", "f4294967296"], false),
    ] {
        let mut source = String::from("module many;\n");
        for name in names {
            source.push_str(&format!(
                "@id(\"many.{name}\")\nfn {name}() -> i64 {{ true }}\n"
            ));
        }
        source.push_str("@id(\"many.main\")\nfn main() -> i64 { 42 }\n");
        std::fs::write(&file, source).unwrap();
        let numeric = json(&["check", path, "--diagnostics", "128"], 1);
        let runs = json(&["check", path, "--diagnostics", "runs"], 1);
        assert_eq!(
            expanded_diagnostic_rows(&runs),
            expanded_diagnostic_rows(&numeric)
        );
        assert_eq!(runs["rows"][0][3].is_array(), expect);
        let token = format!("{}:1", runs["report"].as_str().unwrap());
        let continued = json(
            &["check", path, "--diagnostics", "runs", "--after", &token],
            1,
        );
        assert_eq!(
            expanded_diagnostic_rows(&continued),
            expanded_diagnostic_rows(&numeric)[1..]
        );
        std::fs::write(&file, "module changed;\n").unwrap();
        assert_eq!(
            json(
                &["check", path, "--diagnostics", "runs", "--after", &token],
                1
            )["error"],
            "stale_report"
        );
    }
}

fn batch_check(input: &[u8]) -> Output {
    check_input(&["--batch-json"], input)
}

fn check_input(options: &[&str], input: &[u8]) -> Output {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("check")
        .args(options)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn check_batch_preserves_single_checks_and_repeated_source_identity() {
    use sha2::{Digest, Sha256};
    let dir = TempDir::new("batch-check");
    let good = "module demo;\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    let warning =
        "module demo;\nfn helper() -> i64 { 7 }\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    let bad = "module demo;\n@id(\"app.main\") fn main() -> i64 { missing + wrong }\n";
    // One row names the declaration that set the expectation.
    let related = "module demo;\n@id(\"app.main\") fn main() -> i64 {\n    let mut n = 1;\n    n = true;\n    n\n}\n";
    let sources = [good, "module ?", warning, bad, good, related];
    let result = batch_check(&serde_json::to_vec(&sources).unwrap());
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert!(result.stderr.is_empty());
    let doc: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(doc["schema"], "semaprax.check-batch.v1");
    assert_eq!(doc["items"].as_array().unwrap().len(), sources.len());
    for (index, source) in sources.iter().enumerate() {
        std::fs::write(dir.join("probe.spx"), source).unwrap();
        let single = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(["check", "probe.spx", "--json"])
            .current_dir(dir.path())
            .output()
            .unwrap();
        let rows: Vec<Value> = serde_json::Deserializer::from_slice(&single.stdout)
            .into_iter()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            doc["items"][index],
            serde_json::json!({
                "index":index, "exit":single.status.code().unwrap(), "rows":rows,
                "source":format!("sha256:{:x}", semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes())))
            })
        );
    }
    assert_eq!(doc["items"][2]["rows"][0]["severity"], "warning");
    assert_eq!(doc["items"][5]["rows"][0]["related"][0]["line"], 3);
    assert!(batch_check(&serde_json::to_vec(&[good; 32]).unwrap())
        .status
        .success());
}

#[test]
fn check_batch_rejects_bad_envelopes_before_publishing_any_item() {
    for input in [
        br#"[]"#.to_vec(),
        br#"["source",false]"#.to_vec(),
        br#"["x"][]"#.to_vec(),
        serde_json::to_vec(&vec!["x"; 33]).unwrap(),
        serde_json::to_vec(&["a".repeat(262145)]).unwrap(),
        serde_json::to_vec(&vec!["a".repeat(262144); 4]).unwrap(),
    ] {
        let result = batch_check(&input);
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains("bounded array"));
    }
    assert!(cli(&["check", "--batch-json", "--json"], 2)
        .stdout
        .is_empty());
}

#[test]
fn check_batch_response_limit_never_publishes_a_prefix() {
    // Many shallow statements produce independent name errors. Keep the
    // request well inside all input bounds while overflowing the wire.
    let bad = format!(
        "module demo;\n@id(\"app.main\") fn main() -> i64 {{ {} 0 }}\n",
        "let _ = missing;\n".repeat(900)
    );
    let payload = serde_json::to_vec(&vec![bad; 32]).unwrap();
    assert!(payload.len() < 1 << 20);
    let result = batch_check(&payload);
    assert_eq!(result.status.code(), Some(2), "{:?}", result.stdout.len());
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("response exceeds"));
}

/// A batch row without the optional members that compact routes leave out.
fn plain(row: &Value) -> Value {
    let mut row = row.clone();
    let members = row.as_object_mut().unwrap();
    members.remove("fix");
    members.remove("related");
    row
}

#[test]
fn check_batch_verdict_exact_request_and_diagnostic_parity() {
    use sha2::{Digest, Sha256};
    let good = "module demo;\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    let warning =
        "module demo;\nfn unused() -> i64 { 1 }\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    let bad = "module demo;\n@id(\"app.main\") fn main() -> i64 { wrong + missing }\n";
    let mut request = serde_json::to_vec(&[good, warning, "module ?", bad, good]).unwrap();
    let full = batch_check(&request);
    let doc: Value = serde_json::from_slice(&full.stdout).unwrap();
    let mut prior = Value::Null;
    for _ in 0..2 {
        let compact = check_input(&["--verdict-json"], &request);
        assert!(compact.stderr.is_empty());
        assert_eq!(compact.status.code(), Some(1));
        assert!(compact.stdout.len() < full.stdout.len());
        let reply: Value = serde_json::from_slice(&compact.stdout).unwrap();
        assert_eq!(reply["schema"], "semaprax.check-verdict.v1");
        assert_eq!(
            reply["request"],
            format!(
                "sha256:{:x}",
                semaprax::digest_hex::LowerHex(Sha256::digest(&request))
            )
        );
        assert_ne!(prior, reply["request"]);
        prior = reply["request"].clone();
        assert_eq!(reply["items"].as_array().unwrap().len(), 5);
        for (i, item) in doc["items"].as_array().unwrap().iter().enumerate() {
            let mut rows = vec![item["exit"].clone()];
            rows.extend(
                item["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|row| row["status"] != "verified")
                    .map(plain),
            );
            assert_eq!(reply["items"][i], Value::Array(rows));
        }
        request.push(b' ');
    }
    for invalid in [b"[]".as_slice(), b"[null]", b"[\"x\"]junk"] {
        let output = check_input(&["--verdict-json"], invalid);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn check_batch_session_flushes_and_isolates_each_request() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;
    use std::sync::mpsc;
    use std::time::Duration;
    let good = r#"["module sample; @id(\"app.main\") fn main() -> i64 { 0 }"]"#;
    let bad = r#"["module ?"]"#;
    for verdict in [false, true] {
        let mut flags = vec!["--session-json"];
        if verdict {
            flags.push("--verdict-json");
        }
        let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg("check")
            .args(flags)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (send, recv) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if send.send(line.unwrap()).is_err() {
                    break;
                }
            }
        });
        for frame in [good, bad, good] {
            writeln!(input, "{frame}").unwrap();
            let line = recv
                .recv_timeout(Duration::from_secs(30))
                .unwrap_or_else(|_| {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("expected reply before sending the next frame")
                });
            let baseline = check_input(
                &[if verdict {
                    "--verdict-json"
                } else {
                    "--batch-json"
                }],
                frame.as_bytes(),
            );
            assert_eq!(format!("{line}\n").as_bytes(), baseline.stdout);
        }
        drop(input);
        assert_eq!(child.wait().unwrap().code(), Some(1));
        reader.join().unwrap();
        assert!(recv.try_recv().is_err());
    }
}

#[test]
fn check_batch_session_rejects_malformed_and_excess_frames_atomically() {
    let args = ["--session-json", "--verdict-json"];
    let frame = "[\"module ?\"]\n";
    let single = check_input(&args, frame.as_bytes());
    assert_eq!(single.status.code(), Some(1));
    for malformed in [
        "",
        "\n",
        "[1]\n",
        "[]\n",
        "[\"unterminated\"]",
        "[\"x\"]\r\n",
    ] {
        let out = check_input(&args, malformed.as_bytes());
        assert_eq!(out.status.code(), Some(2), "{malformed}");
        assert!(out.stdout.is_empty());
    }
    let valid = check_input(&args, frame.repeat(64).as_bytes());
    assert_eq!(valid.stdout, single.stdout.repeat(64));
    assert_eq!(valid.status.code(), Some(1));
    for tail in ["junk\n", frame] {
        let wire = format!("{}{tail}", frame.repeat(64));
        let out = check_input(&args, wire.as_bytes());
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(out.stdout, valid.stdout);
    }
    let rejected = check_input(&args, format!("{frame}[]\n{frame}").as_bytes());
    assert_eq!(rejected.status.code(), Some(2));
    assert_eq!(rejected.stdout, single.stdout);
    let multi = serde_json::to_string(&["?"; 32]).unwrap() + "\n";
    let out = check_input(&args, (multi.repeat(4) + frame).as_bytes());
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(out.stdout.iter().filter(|&&b| b == b'\n').count(), 4);
    assert!(String::from_utf8_lossy(&out.stderr).contains("source count"));
    // Exactly 8 MiB including framing, followed by another LF.
    let mut max = format!(
        "{}{}\n",
        frame.trim_end(),
        " ".repeat((1 << 20) - frame.len())
    )
    .repeat(8);
    max.push('\n');
    let out = check_input(&args, max.as_bytes());
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(out.stdout.iter().filter(|&&b| b == b'\n').count(), 8);
    assert!(String::from_utf8_lossy(&out.stderr).contains("input or frame"));
}

#[test]
fn check_batch_brief_raw_source_matches_every_diagnostic() {
    let good = "module demo;\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    let args = ["--brief-json"];
    let result = check_input(&args, good.as_bytes());
    assert_eq!(result.stdout, b"[0]\n");
    assert!(result.status.success());
    for src in [
        "module demo;\nfn unused() -> i64 { 1 }\n@id(\"app.main\") fn main() -> i64 { 0 }\n",
        "module demo;\n// é\n@id(\"app.main\") fn main() -> i64 { missing + wrong }\n",
        "module bad; ?",
        "",
    ] {
        let single = batch_check(&serde_json::to_vec(&[src]).unwrap());
        let reply = check_input(&args, src.as_bytes());
        assert_eq!(reply.status.code(), single.status.code());
        assert!(reply.stderr.is_empty());
        let full: Value = serde_json::from_slice(&single.stdout).unwrap();
        let mut expected = vec![full["items"][0]["exit"].clone()];
        for row in full["items"][0]["rows"].as_array().unwrap() {
            if row["status"] == "verified" {
                continue;
            }
            let loc = &row["location"];
            let span = (!loc.is_null()).then(|| serde_json::json!([loc["start"], loc["end"]]));
            expected.push(serde_json::json!([
                row["severity"],
                row["code"],
                span,
                row["message"]
            ]));
        }
        assert!(expected.len() > 1);
        assert_eq!(
            serde_json::from_slice::<Value>(&reply.stdout).unwrap(),
            Value::Array(expected)
        );
    }
    let mut exact = good.as_bytes().to_vec();
    exact.resize(262144, b' ');
    assert!(check_input(&args, &exact).status.success());
    exact.push(b' ');
    for input in [exact, vec![0xff]] {
        let output = check_input(&args, &input);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
    let out = cli(&["check", "--brief-json", "probe.spx"], 2);
    assert!(out.stdout.is_empty());
}

#[test]
fn check_batch_session_output_limit_keeps_only_complete_replies() {
    // Use files for session I/O so the two sides never block on a full pipe.
    use std::fs::File;
    use std::io::{BufRead, BufReader, Write};
    let root = TempDir::new("check-session-output");
    let source = format!(
        "module many;\n@id(\"app.main\") fn main() -> i64 {{ {} 0 }}\n",
        "let _ = missing;\n".repeat(900)
    );
    let request = serde_json::to_string(&vec![source; 8]).unwrap();
    let expected = batch_check(request.as_bytes());
    assert_eq!(expected.status.code(), Some(1));
    let fit = (16 << 20) / expected.stdout.len();
    assert!(
        (4..16).contains(&fit),
        "unexpected fixture size {}",
        expected.stdout.len()
    );
    let mut input = File::create(root.join("in")).unwrap();
    for _ in 0..=fit {
        writeln!(input, "{request}").unwrap();
    }
    drop(input);
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["check", "--session-json"])
        .stdin(File::open(root.join("in")).unwrap())
        .stdout(File::create(root.join("out")).unwrap())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("session response limit"));
    let mut stream = BufReader::new(File::open(root.join("out")).unwrap());
    let mut line = Vec::new();
    for _ in 0..fit {
        line.clear();
        stream.read_until(b'\n', &mut line).unwrap();
        assert_eq!(line.len(), expected.stdout.len());
        assert!(line == expected.stdout);
    }
    assert!(stream.fill_buf().unwrap().is_empty());
}

#[test]
fn check_edits_flushes_repairs_and_matches_brief() {
    use sha2::{Digest, Sha256};
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;
    use std::sync::mpsc;
    use std::time::Duration;
    let bad = "module demo;\n// é\n@id(\"app.main\") fn main() -> i64 { missing }\n";
    let good = bad.replace("missing", "0");
    let warning =
        "module demo;\nfn unused() -> i64 { 1 }\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    let hash = |s: &str| {
        format!(
            "sha256:{:x}",
            semaprax::digest_hex::LowerHex(Sha256::digest(s.as_bytes()))
        )
    };
    let at = bad.find("missing").unwrap();
    let frames = [
        serde_json::json!([bad]),
        serde_json::json!([hash(bad), at, at + 7, "0"]),
        serde_json::json!([hash(&good), 0, good.len(), warning]),
    ];
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["check", "--edits-json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let (send, recv) = mpsc::channel();
    let stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if send.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    for (frame, source) in frames.iter().zip([bad, good.as_str(), warning]) {
        writeln!(input, "{frame}").unwrap();
        let line = recv
            .recv_timeout(Duration::from_secs(30))
            .unwrap_or_else(|_| {
                let _ = child.kill();
                let _ = child.wait();
                panic!("edit response was not flushed")
            });
        assert_eq!(
            format!("{line}\n").as_bytes(),
            check_input(&["--brief-json"], source.as_bytes()).stdout
        );
    }
    drop(input);
    assert_eq!(child.wait().unwrap().code(), Some(1));
    reader.join().unwrap();
}

#[test]
fn check_edits_refuses_invalid_frames_and_limits_without_partial_reply() {
    use sha2::{Digest, Sha256};
    let source = "module demo; // é\n";
    let hash = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    );
    let first = format!("{}\n", serde_json::json!([source]));
    let baseline = check_input(&["--edits-json"], first.as_bytes());
    for frame in [
        serde_json::json!([hash, 17, 17, "x"]),
        serde_json::json!(["sha256:bad", 0, 0, ""]),
        serde_json::json!([hash, 0, 999, ""]),
        serde_json::json!([hash, -1, 0, ""]),
        serde_json::json!([hash, 0, 0]),
        serde_json::json!([hash, 0, 0, 1]),
    ] {
        let wire = format!("{first}{frame}\n");
        let out = check_input(&["--edits-json"], wire.as_bytes());
        assert_eq!(out.status.code(), Some(2), "{frame}");
        assert_eq!(out.stdout, baseline.stdout);
    }
    for input in ["", "[]\n", "[1]\n", "[\"x\"]", "[\"x\"]\r\n"] {
        let out = check_input(&["--edits-json"], input.as_bytes());
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
    let edit = serde_json::json!([hash, 0, 0, "x"]);
    let out = check_input(
        &["--edits-json"],
        format!("{first}{edit}\n{edit}\n").as_bytes(),
    );
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(out.stdout.iter().filter(|&&b| b == b'\n').count(), 2);
    let large = " ".repeat(256 << 10);
    let digest = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(large.as_bytes()))
    );
    let initial = format!("{}\n", serde_json::json!([large]));
    let noop = format!("{}\n", serde_json::json!([digest, 0, 0, ""]));
    let out = check_input(
        &["--edits-json"],
        format!("{initial}{}", noop.repeat(32)).as_bytes(),
    );
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(out.stdout.iter().filter(|&&b| b == b'\n').count(), 32);
    assert!(cli(&["check", "--edits-json", "probe.spx"], 2)
        .stdout
        .is_empty());
}

fn edit_hash(source: &str) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    )
}

#[test]
fn check_edits_multi_and_full_match_single_source_projections() {
    let good = "module demo;\n// é\n@id(\"app.helper\") fn helper() -> i64 { 1 }\n@id(\"app.main\") fn main() -> i64 { helper() + helper() }\n";
    let renamed = good.replace("helper()", "longer_name()");
    let warning = renamed.replace("@id(\"app.helper\") ", "");
    let bad = warning.replace("longer_name() + longer_name()", "missing + longer_name()");
    let repaired = bad.replace("missing", "0");
    let positions: Vec<_> = good.match_indices("helper()").map(|(i, _)| i).collect();
    let edits: Vec<_> = positions
        .iter()
        .map(|&i| serde_json::json!([i, i + 6, "longer_name"]))
        .collect();
    let sources = [
        good,
        renamed.as_str(),
        warning.as_str(),
        bad.as_str(),
        repaired.as_str(),
    ];
    for full in [false, true] {
        let mut options = vec!["--edits-json", "--multi"];
        if full {
            options.push("--full");
        }
        let mut frames = vec![
            serde_json::json!([good]),
            serde_json::json!([edit_hash(good), edits]),
        ];
        for pair in sources[1..].windows(2) {
            frames.push(serde_json::json!([
                edit_hash(pair[0]),
                [[0, pair[0].len(), pair[1]]]
            ]));
        }
        let wire: String = frames.iter().map(|f| format!("{f}\n")).collect();
        let out = check_input(&options, wire.as_bytes());
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stderr.is_empty());
        let lines: Vec<_> = out.stdout.split_inclusive(|&b| b == b'\n').collect();
        assert_eq!(lines.len(), sources.len());
        for (line, source) in lines.iter().zip(sources) {
            let expected = if full {
                batch_check(&serde_json::to_vec(&[source]).unwrap())
            } else {
                check_input(&["--brief-json"], source.as_bytes())
            };
            assert_eq!(*line, expected.stdout, "source: {source}");
        }
    }
    // Full output also applies to the original single-edit form.
    let at = good.find("helper()").unwrap();
    let edited = good.replacen("helper()", "helper_long()", 1);
    let wire = format!(
        "{}\n{}\n",
        serde_json::json!([good]),
        serde_json::json!([edit_hash(good), at, at + 6, "helper_long"])
    );
    let out = check_input(&["--edits-json", "--full"], wire.as_bytes());
    let lines: Vec<_> = out.stdout.split_inclusive(|&b| b == b'\n').collect();
    assert_eq!(lines.len(), 2);
    for (line, source) in lines.iter().zip([good, edited.as_str()]) {
        assert_eq!(
            *line,
            batch_check(&serde_json::to_vec(&[source]).unwrap()).stdout
        );
    }
}

#[test]
fn check_edits_multi_refuses_invalid_sets_before_reply() {
    let source = "module demo; // é\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    let first = format!("{}\n", serde_json::json!([source]));
    let hash = edit_hash(source);
    let oversized: Vec<_> = (0..129).map(|i| serde_json::json!([i, i, ""])).collect();
    for full in [false, true] {
        let mut options = vec!["--edits-json", "--multi"];
        if full {
            options.push("--full");
        }
        let baseline = check_input(&options, first.as_bytes());
        for frame in [
            serde_json::json!([hash, []]),
            serde_json::json!([hash, [[0, 0, "x"], [0, 0, "y"]]]),
            serde_json::json!([hash, [[0, 3, ""], [2, 4, ""]]]),
            serde_json::json!([hash, [[3, 3, ""], [2, 2, ""]]]),
            serde_json::json!([hash, [[17, 17, "x"]]]), // inside the UTF-8 encoding of é
            serde_json::json!(["sha256:bad", [[0, 0, "x"]]]),
            serde_json::json!([hash, oversized]),
            serde_json::json!([hash, [[0, 0, " ".repeat(262145)]]]),
        ] {
            let out = check_input(&options, format!("{first}{frame}\n").as_bytes());
            assert_eq!(out.status.code(), Some(2), "{frame}");
            assert_eq!(out.stdout, baseline.stdout, "{frame}");
        }
        let edit = serde_json::json!([hash, [[0, 0, " "]]]);
        let out = check_input(&options, format!("{first}{edit}\n{edit}\n").as_bytes());
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(out.stdout.iter().filter(|&&b| b == b'\n').count(), 2);
        // Adjacent edits are valid, and offsets refer to the unmodified source.
        let adjacent = serde_json::json!([hash, [[0, 1, "m"], [1, 2, "o"]]]);
        let out = check_input(&options, format!("{first}{adjacent}\n").as_bytes());
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        assert_eq!(out.stdout.iter().filter(|&&b| b == b'\n').count(), 2);
    }
    let long_source = format!("{source}{}", " ".repeat(128));
    let positions: Vec<_> = (0..128)
        .map(|i| serde_json::json!([source.len() + i, source.len() + i, ""]))
        .collect();
    let wire = format!(
        "{}\n{}\n",
        serde_json::json!([long_source]),
        serde_json::json!([edit_hash(&long_source), positions])
    );
    let out = check_input(&["--edits-json", "--multi"], wire.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(out.stdout.iter().filter(|&&b| b == b'\n').count(), 2);
    for args in [
        vec!["check", "--multi"],
        vec!["check", "--full"],
        vec!["check", "--edits-json", "--full", "--multi"],
        vec!["check", "--edits-json", "--multi", "--multi"],
        vec!["check", "--edits-json", "--full", "--full"],
        vec!["check", "--edits-json", "--multi", "probe.spx"],
    ] {
        assert!(cli(&args, 2).stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn fs_readonly_policy_is_bounded_and_checks_the_whole_module() {
    let pure = "module sample;\n@id(\"main\") fn main() -> i64 { 0 }\n";
    let unused = "module sample;\npermit { fs.write }\n@id(\"main\") fn main() -> i64 { 0 }\n";
    let writer = "module sample;\npermit { fs.write }\n@id(\"sample.writer\") fn writer() -> bool uses { fs.write } { true }\n@id(\"main\") fn main() -> i64 { 0 }\n";
    let read = "module sample;\npermit { fs.read }\n@id(\"main\") fn main() -> i64 { 0 }\n";
    for (source, status, exit) in [
        (pure, "allowed", 0),
        (read, "allowed", 0),
        (unused, "denied", 1),
        (writer, "denied", 1),
    ] {
        let first = check_input(&["--fs-readonly-json"], source.as_bytes());
        assert_eq!(first.status.code(), Some(exit), "{first:?}");
        assert_eq!(
            first.stdout,
            check_input(&["--fs-readonly-json"], source.as_bytes()).stdout
        );
        let report: Value = serde_json::from_slice(&first.stdout).unwrap();
        assert_eq!(report["status"], status);
        if source == writer {
            assert_eq!(report["writers"], serde_json::json!(["sample.writer"]));
        }
    }
    for source in [
        "module ;",
        "module sample;\n@id(\"main\") fn main() -> i64 uses { fs.write } { 0 }\n",
    ] {
        let out = check_input(&["--fs-readonly-json"], source.as_bytes());
        assert_eq!(out.status.code(), Some(1));
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["status"], "invalid");
        let batch = batch_check(serde_json::to_string(&[source]).unwrap().as_bytes());
        let other: Value = serde_json::from_slice(&batch.stdout).unwrap();
        let rows = other["items"][0]["rows"].as_array().unwrap();
        assert_eq!(
            report["diagnostics"],
            Value::Array(rows.iter().map(plain).collect())
        );
    }
    for bytes in [vec![0xff], vec![b'a'; 262145]] {
        let out = check_input(&["--fs-readonly-json"], &bytes);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
    assert_eq!(
        cli(&["check", "--fs-readonly-json", "--json"], 2)
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn check_batch_session_editor_interleaves_exact_verdicts_and_isolated_outlines() {
    let editor = ["--session-json", "--editor-json"];
    let verdict = ["--session-json", "--verdict-json"];
    let source = r#"module probe; @id("probe.main") fn main() -> i64 { 0 }"#;
    let single = serde_json::to_string(source).unwrap();
    let array = format!("[{single}]\n");
    let expected = check_input(&verdict, array.as_bytes());
    assert!(expected.status.success());
    let stream = format!("{array}{single}\n\"module ?\"\n{single}\n{array}");
    let out = check_input(&editor, stream.as_bytes());
    assert!(out.status.success(), "{out:?}");
    let lines: Vec<_> = out.stdout.split_inclusive(|&byte| byte == b'\n').collect();
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[0], expected.stdout);
    assert_eq!(lines[4], lines[0]);
    assert_eq!(lines[3], lines[1]);
    let valid: Value = serde_json::from_slice(lines[1]).unwrap();
    let invalid: Value = serde_json::from_slice(lines[2]).unwrap();
    assert_eq!(valid["projection"]["declarations"][0]["id"], "probe.main");
    assert!(invalid.get("projection").unwrap().is_null());
    assert_ne!(valid["source_sha256"], invalid["source_sha256"]);
    for flags in [&verdict[..], &["--session-json"][..]] {
        let out = check_input(flags, format!("{single}\n").as_bytes());
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
    for bad in ["{}\n", "true\n", "[]\n", "\"unterminated\""] {
        let out = check_input(&editor, bad.as_bytes());
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn check_batch_session_editor_symbols_match_one_shot_and_recover() {
    use std::io::Write;
    use std::process::Stdio;
    let flags = ["--session-json", "--editor-json"];
    let source = r#"module probe;
// score(7) is in a comment 🌱
@id("one") fn score(x:i64)->i64 {x}
@id("root") fn main()->i64 {score(score(1))}
"#;
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["editor-buffer", "symbols"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(source.as_bytes())
        .unwrap();
    let expected = child.wait_with_output().unwrap();
    assert!(expected.status.success());
    let request = serde_json::json!({"symbols":source}).to_string();
    let invalid = serde_json::json!({"symbols":"module ?"});
    let input = format!("{request}\n{invalid}\n{request}\n");
    let run = check_input(&flags, input.as_bytes());
    assert!(run.status.success(), "{run:?}");
    let rows: Vec<_> = run.stdout.split_inclusive(|&byte| byte == b'\n').collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], expected.stdout);
    assert_eq!(rows[2], expected.stdout);
    let rejected: Value = serde_json::from_slice(rows[1]).unwrap();
    assert_eq!(rejected["operation"], "symbols");
    assert!(rejected.get("projection").unwrap().is_null());
    for bad in [
        r#"{"symbols":null}"#,
        r#"{"symbols":"" ,"extra":0}"#,
        r#"{"symbols":"","symbols":"ignored"}"#,
        r#"{"outline":""}"#,
    ] {
        let run = check_input(&flags, format!("{request}\n{bad}\n").as_bytes());
        assert_eq!(run.status.code(), Some(2));
        assert_eq!(run.stdout, expected.stdout);
    }
    for args in [
        &["--session-json"][..],
        &["--session-json", "--verdict-json"][..],
    ] {
        let run = check_input(args, input.as_bytes());
        assert_eq!(run.status.code(), Some(2));
        assert!(run.stdout.is_empty());
    }
}

#[test]
fn check_batch_session_editor_modules_bind_each_alias_and_recover() {
    use sha2::{Digest, Sha256};
    let flags = ["--session-json", "--editor-json"];
    let helper = r#"module helper;
@id("lib.score") fn score(x: i64) -> i64 { x }
"#;
    let probe = r#"module probe;
// 🌱 compute(0)
use function @id("lib.score") from helper as compute;
@id("app.score") fn score(x: i64) -> i64 { x }
@id("app.main") fn main() -> i64 { compute(1) + score(compute(2)) }
"#;
    let request = format!(" {{\"modules\": {}}} ", serde_json::json!([helper, probe]));
    let digest = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(request.as_bytes()))
    );
    let mut stream = format!("{request}\n");
    for invalid in [
        probe.replace("from helper", "from missing"),
        probe.replace("app.score", "lib.score"),
        probe.replace("compute(2)", "compute(true)"),
        helper.to_owned(),
        "module ?".to_owned(),
    ] {
        stream.push_str(&format!(
            "{}\n",
            serde_json::json!({"modules":[helper,invalid]})
        ));
    }
    stream.push_str(&format!(
        "{}\n{request}\n",
        serde_json::json!({"symbols":helper})
    ));
    let out = check_input(&flags, stream.as_bytes());
    assert!(out.status.success(), "{out:?}");
    let rows: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), 8);
    assert_eq!(rows[0], rows[7]);
    assert_eq!(rows[0]["schema"], "semaprax.editor-modules.v1");
    assert_eq!(rows[0]["request"], digest);
    for row in &rows[1..6] {
        assert_eq!(row.get("projection"), Some(&Value::Null), "{row}");
    }
    assert_eq!(rows[6]["operation"], "symbols");
    let p = &rows[0]["projection"];
    assert_eq!(p["functions"][0]["id"], "lib.score", "{p}");
    assert_eq!(p["functions"][1]["id"], "app.score");
    assert_eq!(p["functions"][2]["id"], "app.main");
    let alias = probe.find("compute;").unwrap();
    assert_eq!(
        p["imports"],
        serde_json::json!([{"doc":1,"name":"compute","target":"lib.score","start":alias,"end":alias+7}])
    );
    let calls = p["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 3);
    for (i, (needle, target)) in [
        ("compute(1)", "lib.score"),
        ("score(compute", "app.score"),
        ("compute(2)", "lib.score"),
    ]
    .iter()
    .enumerate()
    {
        let start = probe.find(needle).unwrap();
        let name = needle.split('(').next().unwrap();
        assert_eq!(
            calls[i],
            serde_json::json!({"doc":1,"name":name,"caller":"app.main","target":target,"start":start,"end":start+name.len()})
        );
    }
}

#[test]
fn check_batch_session_editor_modules_limits_and_mode_isolation() {
    let flags = ["--session-json", "--editor-json"];
    let frame = |sources: Vec<&str>| format!("{}\n", serde_json::json!({"modules":sources}));
    for invalid in [
        frame(vec![""]),
        frame(vec![""; 17]),
        frame(vec![&"x".repeat(131073); 2]),
        "{\"modules\":[\"\",\"\"],\"modules\":[]}\n".into(),
        "{\"modules\":[\"\",\"\"],\"symbols\":\"\"}\n".into(),
        "{\"modules\":[\"\",null]}\n".into(),
    ] {
        let out = check_input(&flags, invalid.as_bytes());
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
    let full = frame(vec!["module ?"; 16]).repeat(8);
    for options in [
        &["--session-json"][..],
        &["--session-json", "--verdict-json"][..],
    ] {
        let out = check_input(options, full.as_bytes());
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
    let ok = check_input(&flags, full.as_bytes());
    assert!(ok.status.success());
    assert_eq!(ok.stdout.iter().filter(|&&b| b == b'\n').count(), 8);
    let fail = check_input(&flags, format!("{full}[\"\"]\n").as_bytes());
    assert_eq!(fail.status.code(), Some(2));
    assert_eq!(fail.stdout, ok.stdout);
}

#[test]
fn check_batch_session_editor_review_callbacks_and_protocol_isolation() {
    use sha2::{Digest, Sha256};
    let flags = ["--session-json", "--editor-json"];
    let helper = r#"module helper;
@id("lib.score") fn score(x:i64)->i64 {x}
"#;
    let probe = r#"module probe;
use function @id("lib.score") from helper as compute;
// 🌿 cb(0)
@id("entry") fn main()->i64 {
    let cb = compute;
    cb(1) + compute(cb(2))
}
"#;
    let req = format!("  {} ", serde_json::json!({"moduleReview":[helper,probe]}));
    let old = serde_json::json!({"modules":[helper,probe]});
    let agreed = serde_json::json!({"moduleReview":[helper,probe.replace("let cb = compute;", "let cb = if true { compute } else { compute };")]});
    let run = check_input(
        &flags,
        format!("{req}\n{old}\n{agreed}\n{req}\n").as_bytes(),
    );
    assert!(run.status.success(), "{run:?}");
    let rows: Vec<Value> = String::from_utf8(run.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0], rows[3]);
    assert_eq!(rows[0]["schema"], "semaprax.editor-module-review.v2");
    assert_eq!(
        rows[0]["request"],
        format!(
            "sha256:{:x}",
            semaprax::digest_hex::LowerHex(Sha256::digest(req.as_bytes()))
        )
    );
    assert_eq!(
        rows[0]["diagnostics"],
        serde_json::json!([]),
        "{:?}",
        rows[0]
    );
    assert_eq!(rows[1]["schema"], "semaprax.editor-modules.v1");
    assert!(rows[1].get("diagnostics").is_none());
    assert!(rows[1]["projection"].is_null());
    callback_targets::assert_agreed_imports(&rows[2]);
    let site = |needle: &str, name: &str| {
        let start = probe.find(needle).unwrap();
        serde_json::json!({"caller":"entry","target":"lib.score","doc":1,"name":name,"start":start,"end":start+name.len()})
    };
    let p = &rows[0]["projection"];
    assert_eq!(
        p["references"],
        serde_json::json!([site("compute;\n    cb", "compute")])
    );
    assert_eq!(
        p["calls"],
        serde_json::json!([site("compute(cb", "compute")])
    );
    let local = |needle: &str| {
        let start = probe.find(needle).unwrap();
        serde_json::json!({"caller":"entry","targets":["lib.score"],"resolution":"exact","doc":1,"name":"cb","start":start,"end":start+2})
    };
    assert_eq!(
        p["indirect"],
        serde_json::json!([local("cb(1)"), local("cb(2)")])
    );
    for bad in [
        r#"{"moduleReview":["a","b"],"modules":[]}"#,
        r#"{"moduleReview":["one"]}"#,
        r#"{"moduleReview":[1,2]}"#,
        r#"{"moduleReview":["",""],"moduleReview":[]}"#,
    ] {
        let out = check_input(&flags, format!("{bad}\n").as_bytes());
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
    for opts in [
        &["--session-json"][..],
        &["--session-json", "--verdict-json"][..],
    ] {
        let out = check_input(opts, format!("{req}\n").as_bytes());
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn check_batch_session_editor_review_error_locations_recover() {
    let flags = ["--session-json", "--editor-json"];
    let a = "module a;\n@id(\"lib\") fn score(x:i64)->i64 {x}\n";
    let b="module b;\nuse function @id(\"lib\") from a as compute;\n// 🌿\n@id(\"entry\") fn main()->i64 { compute(2) }\n";
    let bad = "// 🌿\nmodule ?";
    let frame = |text: &str| format!("{}\n", serde_json::json!({"moduleReview":[a,text]}));
    let input =
        frame(b) + &frame(bad) + &frame(&b.replace("compute(2)", "compute(true)")) + &frame(b);
    let out = check_input(&flags, input.as_bytes());
    assert!(out.status.success());
    let rows: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0], rows[3]);
    assert!(rows[0]["projection"].is_object());
    for r in &rows[1..3] {
        assert!(r["projection"].is_null());
        let d = &r["diagnostics"][0];
        assert!(d["code"].as_str().unwrap().starts_with("SPX-"));
        assert!(!d["message"].as_str().unwrap().contains(".spx"));
        assert!((1..=512).contains(&d["message"].as_str().unwrap().len()));
    }
    let diagnostic = &rows[1]["diagnostics"][0];
    assert_eq!(diagnostic["doc"], 1);
    assert_eq!(diagnostic["start"], bad.find('?').unwrap());
    assert_eq!(diagnostic["end"], bad.len());
}

#[test]
fn check_batch_session_editor_review_import_shadow_and_ordinal() {
    let helper = r#"module helper;
@id("lib.score") fn score(x:i64)->i64 {x}
"#;
    let request = |body: &str| {
        let probe = format!(
            r#"module probe;
use function @id("lib.score") from helper as compute;
@id("entry") fn main()->i64 {{ {body} }}
"#
        );
        serde_json::json!({"moduleReview":[helper,probe]})
    };
    let active = request("let n = 2; let cb = compute; cb(n)");
    let local = request("let compute = compute(2); let local = compute; local");
    let run = check_input(
        &["--session-json", "--editor-json"],
        format!("{active}\n{local}\n").as_bytes(),
    );
    assert!(run.status.success(), "{run:?}");
    let rows: Vec<Value> = String::from_utf8(run.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert_eq!(row["diagnostics"], serde_json::json!([]), "{row}");
    }
    let p = &rows[0]["projection"];
    assert_eq!(p["calls"], serde_json::json!([]));
    assert_eq!(p["references"][0]["target"], "lib.score");
    assert_eq!(p["indirect"][0]["targets"][0], "lib.score");
    let p = &rows[1]["projection"];
    assert_eq!(p["calls"][0]["target"], "lib.score");
    assert_eq!(p["references"], serde_json::json!([]));
    assert_eq!(p["indirect"], serde_json::json!([]));
}

#[path = "diagnostic_pages/callback_targets.rs"]
mod callback_targets;

#[path = "diagnostic_pages/lint_review.rs"]
mod lint_review;

#[path = "diagnostic_pages/triage.rs"]
mod triage;
