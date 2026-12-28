//! One-shot in-memory editor projections over exact stdin bytes.
#[path = "editor_buffer/calls.rs"]
mod calls;
#[path = "editor_buffer/complete.rs"]
mod complete;
#[path = "editor_buffer/hierarchy.rs"]
mod hierarchy;
#[path = "editor_buffer/hints.rs"]
mod hints;
#[path = "editor_buffer/incremental.rs"]
mod incremental;
#[path = "editor_buffer/markers.rs"]
mod markers;
#[path = "editor_buffer/methods.rs"]
mod methods;
#[path = "editor_buffer/session.rs"]
mod session;
#[path = "../support/shadowed_calls.rs"]
mod shadowed_calls;
#[path = "editor_buffer/sketch.rs"]
mod sketch;
#[path = "editor_buffer/sketch_edits.rs"]
mod sketch_edits;
#[path = "editor_buffer/sketch_review.rs"]
mod sketch_review;

use crate::temp_dir::TempDir;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::process::{Command, Stdio};

fn invoke(op: &str, bytes: &[u8]) -> std::process::Output {
    invoke_args(&[op], bytes)
}

fn invoke_args(args: &[&str], bytes: &[u8]) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("editor-buffer")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(bytes);
    child.wait_with_output().unwrap()
}

#[test]
fn editor_buffer_query_and_format_are_byte_bound_and_read_only() {
    let source =
        b"module demo;\n// \xf0\x9f\x98\x80\n@id(\"demo.main\")\nfn main() -> i64 { 42 }\n";
    for op in ["query", "format-edits"] {
        let output = invoke(op, source);
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty());
        let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(doc["schema"], "semaprax.editor-buffer.v1");
        assert_eq!(doc["operation"], op);
        assert_eq!(
            doc["source_sha256"],
            format!(
                "sha256:{:x}",
                semaprax::digest_hex::LowerHex(Sha256::digest(source))
            )
        );
        if op == "query" {
            assert_eq!(doc["projection"]["schema"], "semaprax.query.v1");
        } else {
            assert_eq!(doc["projection"]["schema"], "semaprax.fmt-edits.v1");
        }
        assert_eq!(invoke(op, source).stdout, output.stdout);
    }
}

#[test]
fn editor_buffer_refuses_invalid_or_oversized_input_and_usage() {
    for source in [&b"\xff"[..], &b"module ?"[..]] {
        let result = invoke("query", source);
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
    }
    let over = vec![b' '; 16 * 1024 * 1024 + 1];
    let result = invoke("query", &over);
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    let edge = vec![b' '; 16 * 1024 * 1024];
    let at_limit = invoke("query", &edge);
    assert_eq!(at_limit.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&at_limit.stderr).contains("could not be parsed"));
    let result = invoke("bad", b"");
    assert_eq!(result.status.code(), Some(2));
    assert!(result.stdout.is_empty());
}

#[test]
fn editor_buffer_matches_file_query_and_formatter_with_crlf() {
    let root = TempDir::new("editor-buffer-parity");
    let path = root.join("sample.spx");
    let source =
        b"module demo;\r\n// \xf0\x9f\x98\x80\r\n@id(\"demo.main\")\r\nfn main() -> i64 { 42 }\r\n";
    std::fs::write(&path, source).unwrap();
    let query = invoke("query", source);
    assert!(query.status.success(), "{query:?}");
    let query_buffer: Value = serde_json::from_slice(&query.stdout).unwrap();
    let file_query = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("query")
        .arg(&path)
        .arg("--json")
        .output()
        .unwrap();
    assert!(file_query.status.success(), "{file_query:?}");
    let query_file: Value = serde_json::from_slice(&file_query.stdout).unwrap();
    assert_eq!(query_buffer["projection"], query_file);
    let formatting = invoke("format-edits", source);
    assert!(formatting.status.success(), "{formatting:?}");
    let formatted_buffer: Value = serde_json::from_slice(&formatting.stdout).unwrap();
    let file_format = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("fmt")
        .arg(&path)
        .args(["--check", "--edits"])
        .output()
        .unwrap();
    assert!(
        matches!(file_format.status.code(), Some(0 | 1)),
        "{file_format:?}"
    );
    let mut formatted_file: Value = serde_json::from_slice(&file_format.stdout).unwrap();
    if let Some(changes) = formatted_file["changes"].as_array_mut() {
        for row in changes {
            row["path"] = "editor.spx".into();
        }
    }
    assert_eq!(formatted_buffer["projection"], formatted_file);
    assert_eq!(std::fs::read(path).unwrap(), source);
    let rejected = b"module demo;\n@id(\"demo.main\")\nfn main() -> i64 { true }\n";
    assert_eq!(invoke("query", rejected).status.code(), Some(1));
    assert!(invoke("format-edits", rejected).status.success());
}

#[test]
fn editor_buffer_check_distinguishes_diagnostics_from_protocol_errors() {
    let source = "module demo;\r\n// 🍎\r\n@id(\"app.main\")\r\nfn main() -> i64 { true }\r\n";
    for (text, expected) in [
        (source.to_owned(), "rejected"),
        (source.replace("true", "42"), "valid"),
        (source.replace("true }", "42"), "rejected"),
        (
            source.replace("true", "42").replace(
                "@id(\"app.main\")",
                "fn helper() -> i64 { 1 }\n@id(\"app.main\")",
            ),
            "valid",
        ),
    ] {
        let out = invoke("check", text.as_bytes());
        assert!(out.status.success(), "{out:?}");
        assert!(out.stderr.is_empty());
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(doc["schema"], "semaprax.editor-buffer.v1");
        assert_eq!(doc["operation"], "check");
        assert_eq!(
            doc["source_sha256"],
            format!(
                "sha256:{:x}",
                semaprax::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
            )
        );
        let report = &doc["projection"];
        assert_eq!(report["status"], expected);
        let rows = report["diagnostics"].as_array().unwrap();
        let original = match semaprax::check(&text, "editor.spx") {
            Ok(p) => semaprax::verify::verify(&p),
            Err(d) => d,
        };
        assert_eq!(rows.len(), original.len());
        for (row, d) in rows.iter().zip(original) {
            let span = d.span.unwrap();
            assert!(text.get(span.start..span.end).is_some());
            assert_eq!(
                row,
                &serde_json::json!({"code":d.code,"severity":d.severity.as_str(),
                "message":d.message.as_ref(),"start":span.start,"end":span.end})
            );
        }
        if text.contains("helper") {
            assert!(rows
                .iter()
                .any(|r| r["code"] == "SPX-S103" && r["severity"] == "warning"));
        } else if expected == "rejected" {
            assert!(rows.iter().any(|r| r["severity"] == "error"));
        } else {
            assert!(rows.is_empty());
        }
    }
    let invalid = invoke("check", b"\xff");
    assert_eq!(invalid.status.code(), Some(1));
    assert!(invalid.stdout.is_empty());
}

const SITES: &str = concat!(
    "module demo;\r\n// 😀 helper in comment\r\n",
    "@id(\"demo.helper\")\r\nfn helper() -> i64 { 7 }\r\n",
    "@id(\"demo.other\")\r\nfn other(helper: i64) -> i64 { helper }\r\n",
    "@id(\"app.main\")\r\nfn main() -> i64 ensures result == helper() + helper() { helper() + helper() }\r\n",
);

fn site_digest(source: &str) -> String {
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    )
}

fn projection(args: &[&str], source: &str) -> Value {
    let out = invoke_args(args, source.as_bytes());
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty());
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["schema"], "semaprax.editor-buffer.v1");
    assert_eq!(doc["operation"], args[0]);
    assert_eq!(doc["source_sha256"], site_digest(source));
    doc["projection"].clone()
}

#[test]
fn editor_buffer_sites_resolve_contracts_repeats_and_cursor_boundaries() {
    use serde_json::json;
    let sites = projection(&["symbols"], SITES);
    let functions = json!([
        {"id":"demo.helper","name":"helper","start":64,"end":70},
        {"id":"demo.other","name":"other","start":109,"end":114},
        {"id":"app.main","name":"main","start":167,"end":171}
    ]);
    let calls = [199, 210, 221, 232].map(
        |start| json!({"caller":"app.main","target":"demo.helper","start":start,"end":start+6}),
    );
    assert_eq!(sites, json!({"functions":functions,"calls":calls}));
    let at = |offset: usize| projection(&["at", &offset.to_string()], SITES)["match"].clone();
    assert_eq!(
        at(65),
        json!({"function":functions[0],"call":null,"uses":4})
    );
    assert_eq!(
        at(237),
        json!({"function":functions[0],"call":calls[3],"uses":4})
    );
    for offset in [
        SITES.find("helper").unwrap(),
        SITES.find("helper\"").unwrap(),
        SITES.find("helper:").unwrap(),
        SITES.find("{ helper }").unwrap() + 2,
        70,
        238,
        SITES.len(),
    ] {
        assert_eq!(at(offset), Value::Null);
    }
    let shifted = format!("// drift\n{SITES}");
    assert_eq!(projection(&["symbols"], &shifted)["calls"][0]["start"], 208);
}

#[test]
fn editor_buffer_at_batch_preserves_order_duplicates_and_nulls() {
    // Last call first, then a declaration, comment, postcondition call,
    // a duplicate, a token end, an unused declaration and EOF.
    let eof = SITES.len().to_string();
    let comment = SITES.find('😀').unwrap().to_string();
    let offsets = ["237", "65", &comment, "199", "237", "70", "109", &eof];
    let mut args = vec!["at-batch"];
    args.extend(offsets);
    let batch = projection(&args, SITES);
    let singles = offsets.map(|at| projection(&["at", at], SITES)["match"].clone());
    assert_eq!(batch, serde_json::json!({"matches": singles}));
    assert_eq!(batch["matches"][0]["call"]["start"], 232);
    assert_eq!(batch["matches"][1]["uses"], 4);
    assert_eq!(batch["matches"][3]["call"]["start"], 199);
    assert_eq!(batch["matches"][6]["uses"], 0);
    for i in [2, 5, 7] {
        assert!(batch["matches"][i].is_null());
    }

    let one = projection(&["at-batch", "65"], SITES);
    assert_eq!(one, serde_json::json!({"matches": [singles[1]]}));
    let mut many = vec!["at-batch"];
    many.extend(["65"; 64]);
    assert_eq!(
        projection(&many, SITES)["matches"],
        Value::Array(vec![singles[1].clone(); 64])
    );
}

#[test]
fn editor_buffer_at_batch_refuses_the_whole_request() {
    let reject = |args: &[&str], source: &[u8], code| {
        let out = invoke_args(args, source);
        assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
    };
    reject(&["at-batch"], SITES.as_bytes(), 2);
    let mut many = vec!["at-batch"];
    many.extend(["65"; 65]);
    reject(&many, SITES.as_bytes(), 2);
    for bad in ["", "-1", "+1", "2.0", "18446744073709551616"] {
        reject(&["at-batch", "65", bad, "199"], SITES.as_bytes(), 2);
    }
    for bad in [SITES.len() + 1, SITES.find('😀').unwrap() + 1] {
        reject(
            &["at-batch", "65", &bad.to_string(), "199"],
            SITES.as_bytes(),
            1,
        );
    }
    let args = ["at-batch", "65", "199"];
    reject(&args, b"\xff", 1);
    reject(
        &args,
        SITES.replace("@id(\"demo.helper\")", "").as_bytes(),
        1,
    );
    reject(
        &args,
        SITES.replace("helper() +", "absent() +").as_bytes(),
        1,
    );
    let mut over = SITES.as_bytes().to_vec();
    over.resize(1024 * 1024 + 1, b' ');
    reject(&args, &over, 1);
}

#[test]
fn editor_buffer_rename_preserves_raw_non_sites_and_ids() {
    let preview = projection(&["rename", "demo.helper", "compute"], SITES);
    let candidate = SITES.replace("helper()", "compute()");
    let edits =
        [64, 199, 210, 221, 232].map(|start| serde_json::json!({"start":start,"end":start+6}));
    assert_eq!(
        preview,
        serde_json::json!({"target":"demo.helper","replacement":"compute","name":"helper","candidate_sha256":site_digest(&candidate),"edits":edits})
    );
    let updated = projection(&["symbols"], &candidate);
    assert_eq!(updated["functions"][0]["id"], "demo.helper");
    assert_eq!(updated["calls"][3]["target"], "demo.helper");
}

#[test]
fn editor_buffer_sites_refuse_bad_requests_capture_and_unchecked_source() {
    let refused = |args: &[&str], source: &str| {
        let out = invoke_args(args, source.as_bytes());
        assert_eq!(out.status.code(), Some(1), "{args:?} {out:?}");
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains("outside checked navigation profile"));
    };
    for name in ["main", "other", "helper", "fn", "x y", "1x", "bad\nname"] {
        refused(&["rename", "demo.helper", name], SITES);
    }
    for id in ["app.main", "missing", "demo.helper\nrename"] {
        refused(&["rename", id, "compute"], SITES);
    }
    refused(
        &["rename", "demo.helper", "compute"],
        &SITES.replace(
            "{ helper() + helper() }",
            "{ let compute = 0; helper() + helper() + compute }",
        ),
    );
    for offset in [SITES.len() + 1, SITES.find('😀').unwrap() + 1] {
        refused(&["at", &offset.to_string()], SITES);
    }
    refused(&["symbols"], &SITES.replace("@id(\"demo.helper\")", ""));
    refused(&["symbols"], &SITES.replace("helper() +", "absent() +"));
    assert_eq!(
        invoke_args(&["at", "-1"], SITES.as_bytes()).status.code(),
        Some(2)
    );
    assert_eq!(
        invoke("symbols", &vec![b' '; 1024 * 1024 + 1])
            .status
            .code(),
        Some(1)
    );
}

#[test]
fn editor_buffer_explain_preserves_all_rows_and_counts_across_pages() {
    let source = format!(
        "module demo;\r\n// {}\r\n{}@id(\"app.main\")\r\nfn main() -> i64 {{ false }}\r\n",
        "😀".repeat(33),
        (0..10)
            .map(|i| format!("fn f{i}() -> i64 {{ {i} }}\r\n"))
            .collect::<String>()
    );
    let check = projection(&["check"], &source);
    let diagnostics = check["diagnostics"].as_array().unwrap();
    assert!(diagnostics.len() > 1);
    let errors = diagnostics
        .iter()
        .filter(|d| d["severity"] == "error")
        .count();
    assert!(errors > 0);
    let mut offset = 0;
    let mut pages = 0;
    loop {
        let out = invoke_args(&["explain", &offset.to_string(), "900"], source.as_bytes());
        assert!(out.status.success(), "{out:?}");
        assert!(out.stdout.len() <= 900 && out.stdout.ends_with(b"\n"));
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(doc["source_sha256"], site_digest(&source));
        let page = &doc["projection"];
        assert_eq!(page["status"], "rejected");
        assert_eq!(page["total"], diagnostics.len());
        assert_eq!(page["errors"], errors);
        assert_eq!(page["warnings"], diagnostics.len() - errors);
        assert_eq!(page["offset"], offset);
        let rows = page["diagnostics"].as_array().unwrap();
        assert!(!rows.is_empty());
        for row in rows {
            for key in ["code", "severity", "start", "end", "message"] {
                assert_eq!(row[key], diagnostics[offset][key]);
            }
            assert!(row.get("help").is_some());
            for (name, key) in [("from", "start"), ("to", "end")] {
                let prefix = &source[..row[key].as_u64().unwrap() as usize];
                assert_eq!(
                    row[name],
                    serde_json::json!([
                        prefix.matches('\n').count(),
                        prefix.rsplit('\n').next().unwrap().encode_utf16().count()
                    ])
                );
            }
            let excerpt = &row["excerpt"];
            let (lo, hi) = (
                excerpt["start"].as_u64().unwrap() as usize,
                excerpt["end"].as_u64().unwrap() as usize,
            );
            assert!(hi - lo <= 128);
            assert_eq!(excerpt["text"], source[lo..hi]);
            offset += 1;
        }
        pages += 1;
        if page["next"].is_null() {
            break;
        }
        assert_eq!(page["next"], offset);
    }
    assert!(pages > 1);
    assert_eq!(offset, diagnostics.len());
}

#[test]
fn editor_buffer_explain_exact_limit_and_eof() {
    for s in [
        "module demo;\n@id(\"app.main\")\nfn main() -> i64 { 1 }\n",
        "module demo;\r\n// 😀\r\nfn main(",
    ] {
        let wire = invoke_args(&["explain", "0", "4096"], s.as_bytes());
        assert!(wire.status.success(), "{wire:?}");
        let bytes = wire.stdout.len();
        assert_eq!(
            invoke_args(&["explain", "0", &bytes.to_string()], s.as_bytes()).stdout,
            wire.stdout
        );
        let doc: Value = serde_json::from_slice(&wire.stdout).unwrap();
        assert!(doc["projection"]["next"].is_null());
        let total = doc["projection"]["total"].as_u64().unwrap();
        assert_eq!(total, if s.ends_with('(') { 1 } else { 0 });
        if total == 1 {
            let row = &doc["projection"]["diagnostics"][0];
            assert_eq!(row["end"], s.len());
            assert_eq!(row["excerpt"]["text"], s);
        }
        for (start, cap, code) in [
            ("0", (bytes - 1).to_string(), 1),
            ("900", "4096".into(), 1),
            ("-1", "900".into(), 2),
            ("0", "0".into(), 2),
            ("0", "16777217".into(), 2),
        ] {
            let bad = invoke_args(&["explain", start, &cap], s.as_bytes());
            assert_eq!(bad.status.code(), Some(code));
            assert!(bad.stdout.is_empty());
        }
    }
}

#[test]
fn editor_buffer_triage_groups_by_code_prioritizes_errors_and_indexes_explain() {
    let source = format!(
        "module demo;\r\n// 🐦\r\n{}@id(\"app.main\")\r\nfn main() -> i64 {{ false }}\r\n",
        (0..10)
            .map(|i| format!("fn f{i}() -> i64 {{ {i} }}\r\n"))
            .collect::<String>()
    );
    let check = projection(&["check"], &source);
    let rows = check["diagnostics"].as_array().unwrap();
    let wire = invoke_args(&["triage", "4096"], source.as_bytes());
    let report = projection(&["triage", &wire.stdout.len().to_string()], &source);
    assert_eq!(report["status"], "rejected");
    assert_eq!(report["total"], rows.len());
    assert_eq!(report["omitted_groups"], 0);
    let groups = report["groups"].as_array().unwrap();
    assert_eq!(report["group_count"], groups.len());
    assert!(groups.len() >= 2 && groups.len() < rows.len());
    assert_eq!(groups[0]["first"]["severity"], "error");
    assert!(report["warnings"].as_u64().unwrap() > 0);
    for group in groups {
        let first = &group["first"];
        let indices: Vec<_> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r["code"] == first["code"] && r["severity"] == first["severity"])
            .map(|(i, _)| i)
            .collect();
        assert_eq!(group["offset"], indices[0]);
        assert_eq!(group["count"], indices.len());
        assert_eq!(*first, rows[indices[0]]);
        let page = projection(&["explain", &indices[0].to_string(), "4096"], &source);
        for (k, v) in first.as_object().unwrap() {
            assert_eq!(page["diagnostics"][0][k], *v);
        }
    }
    let small = projection(&["triage", &(wire.stdout.len() - 1).to_string()], &source);
    assert_eq!(small["omitted_groups"], 1);
    assert_eq!(small["groups"][0], groups[0]);
    for field in ["errors", "warnings", "total", "status", "group_count"] {
        assert_eq!(small[field], report[field]);
    }
}

#[test]
fn editor_buffer_triage_requires_exact_wire_space_and_valid_arguments() {
    for s in [
        "module demo;\n@id(\"app.main\")\nfn main() -> i64 { 1 }\n",
        "module demo;\r\n// 😀\r\nfn main(",
    ] {
        let out = invoke_args(&["triage", "4096"], s.as_bytes());
        assert!(out.status.success());
        let bytes = out.stdout.len();
        assert_eq!(
            invoke_args(&["triage", &bytes.to_string()], s.as_bytes()).stdout,
            out.stdout
        );
        let short = invoke_args(&["triage", &(bytes - 1).to_string()], s.as_bytes());
        assert_eq!(short.status.code(), Some(1));
        assert!(short.stdout.is_empty());
    }
    for limit in ["", "+1", "-1", "0", "16777217", "１２"] {
        let bad = invoke_args(&["triage", limit], b"");
        assert_eq!(bad.status.code(), Some(2));
        assert!(bad.stdout.is_empty());
    }
}

fn assert_checked_suggestion(source: &str, expected: &str) -> Value {
    let report = projection(&["suggest", "65536"], source);
    assert_eq!(report["status"], "rejected", "{report}");
    assert_eq!(report["outcome"], "checked", "{report}");
    assert_eq!(report["candidate_sha256"], site_digest(expected));
    let mut rebuilt = source.to_owned();
    for row in report["edits"].as_array().unwrap().iter().rev() {
        let start = row[0].as_u64().unwrap() as usize;
        let end = row[1].as_u64().unwrap() as usize;
        assert!(source.get(start..end).is_some());
        assert!(row[3].as_str().unwrap().starts_with("SPX-"));
        rebuilt.replace_range(start..end, row[2].as_str().unwrap());
    }
    assert_eq!(rebuilt, expected);
    let preview = projection(
        &["preview", &site_digest(source), &site_digest(expected)],
        source,
    );
    assert_eq!(preview["source"], expected);
    assert_eq!(preview["status"], "valid");
    assert_eq!(preview["warnings"], report["candidate_warnings"]);
    assert_eq!(projection(&["check"], expected)["status"], "valid");
    assert_eq!(
        projection(&["suggest", "4096"], expected)["outcome"],
        "unchanged"
    );
    report
}

#[test]
fn editor_buffer_suggest_preserves_original_offsets_and_checked_graph() {
    let original="module demo;\r\n  # 📚 First\r\n// 22i64\r\n# second\r\n@id(\"app.main\")\r\nfn main() -> i64 = { 42i64 }\r\n";
    let expected="module demo;\r\n  // 📚 First\r\n// 22i64\r\n// second\r\n@id(\"app.main\")\r\nfn main() -> i64  { 42 }\r\n";
    let report = assert_checked_suggestion(original, expected);
    assert_eq!(report["edits"].as_array().unwrap().len(), 4);
    let root = TempDir::new("editor-suggest");
    let path = root.join("preview.spx");
    std::fs::write(&path, expected).unwrap();
    let graph = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("graph")
        .arg(&path)
        .output()
        .unwrap();
    assert!(graph.status.success(), "{graph:?}");
    let doc: Value = serde_json::from_slice(&graph.stdout).unwrap();
    assert!(doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["id"] == "app.main" && n["persistent"] == true));
    assert_eq!(
        projection(&["query"], expected)["schema"],
        "semaprax.query.v1"
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), expected);
}

#[test]
fn editor_buffer_suggest_call_typos_in_one_round_at_original_byte_offsets() {
    let source = concat!(
        "module demo;\r\n// 📚 clipp(3) and scle(4) stay here\r\n",
        "@id(\"demo.clip\") fn clip(n: i64) -> i64 { n }\r\n",
        "@id(\"demo.scale\") fn scale(n: i64) -> i64 { clipp(n) * 2 }\r\n",
        "// 東京\r\n@id(\"app.main\") fn main() -> i64 { scle(21) }\r\n",
    );
    let expected = source
        .replace("clipp(n)", "clip(n)")
        .replace("scle(21)", "scale(21)");
    let report = assert_checked_suggestion(source, &expected);
    let first = source.rfind("clipp").unwrap();
    let second = source.rfind("scle").unwrap();
    assert_eq!(report["rounds"], 1);
    assert_eq!(
        report["edits"],
        serde_json::json!([
            [first, first + 5, "clip", "SPX-T203"],
            [second, second + 4, "scale", "SPX-T203"]
        ])
    );
}

#[test]
fn editor_buffer_suggest_call_typos_withholds_unsafe_or_incomplete_repairs() {
    let withheld = |source: &str| {
        let check = projection(&["check"], source);
        assert!(
            check["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["code"] == "SPX-T203"),
            "{source}: {check}"
        );
        let report = projection(&["suggest", "4096"], source);
        assert_eq!(report["outcome"], "unsupported", "{source}: {report}");
        assert_eq!(report["edits"], serde_json::json!([]));
        assert!(report.get("candidate_sha256").is_none());
    };
    for call in ["clipp(1, 2)", "car(1)", "row2(1)", "maim()"] {
        withheld(&format!(
            "module demo;\n\
             @id(\"demo.clip\") fn clip(n: i64) -> i64 {{ n }}\n\
             @id(\"demo.cap\") fn cap(n: i64) -> i64 {{ n }}\n\
             @id(\"demo.cat\") fn cat(n: i64) -> i64 {{ n }}\n\
             @id(\"demo.row\") fn row1(n: i64) -> i64 {{ n }}\n\
             @id(\"demo.read\") fn read() -> i64 {{ {call} }}\n\
             @id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
        ));
    }
    // Even an already permitted effect would change what the caller does.
    let effect = "module demo;\npermit { clock.read }\n\
                  @id(\"demo.tick\") fn tick() -> i64 uses { clock.read } { 1 }\n\
                  @id(\"app.main\") fn main() -> i64 uses { clock.read } { tickk() }\n";
    assert_eq!(
        projection(&["check"], &effect.replace("tickk()", "tick()"))["status"],
        "valid"
    );
    withheld(effect);
    // A safe first edit must not escape when another function still fails.
    withheld(
        "module demo;\n\
         @id(\"demo.clip\") fn clip(n: i64) -> i64 { n }\n\
         @id(\"demo.read\") fn read() -> i64 { clipp(42) }\n\
         @id(\"app.main\") fn main() -> i64 { true }\n",
    );
}

#[test]
fn editor_buffer_suggest_call_typos_refuses_shadowed_calls() {
    for source in shadowed_calls::sources() {
        let check = projection(&["check"], &source);
        assert!(
            check["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["code"] == "SPX-T203"),
            "{check}"
        );
        let report = projection(&["suggest", "4096"], &source);
        assert_eq!(report["outcome"], "unsupported", "{source}: {report}");
        assert_eq!(report["edits"], serde_json::json!([]));
        assert!(report.get("candidate_sha256").is_none());
    }
}

#[test]
fn editor_buffer_suggest_groups_literals_and_rechecks_warnings() {
    let original="module demo;\nfn helper() -> i64 { 7 }\n@id(\"app.main\") fn main() -> i64 { let a: u8 = 255; let b: usize = 0; let c: i32 = 2147483647; 42 }\n";
    // The annotated usize binding already accepts the bare zero.
    let expected = original
        .replace("255;", "255u8;")
        .replace("2147483647;", "2147483647i32;");
    let report = assert_checked_suggestion(original, &expected);
    assert_eq!(report["edits"].as_array().unwrap().len(), 2);
    assert_eq!(report["rounds"], 1);
    assert!(report["candidate_warnings"].as_u64().unwrap() > 0);
    let original =
        "module demo;\n@id(\"app.main\") fn main() -> i64 { let a = \"a+b\" + \"# 3i64\"; 0 }\n";
    // String `+` is admitted source, so there is nothing to repair.
    let report = projection(&["suggest", "4096"], original);
    assert_eq!(report["outcome"], "unchanged", "{report}");
}

#[test]
fn editor_buffer_suggest_drops_partial_and_ambiguous_repairs() {
    for body in [
        "let x: bool = 1; 0",
        "let x: u8 = 256; 0",
        "let x: i32 = 1 + 2; 0",
        "let x = \"a\"; let y = x - \"b\"; 0",
        "42i64foo",
        "0 # comment",
        "let y: i32 = 2; false",
        "9223372036854775808i64",
        "let x = \"a\" - // important\n \"b\"; 0",
    ] {
        let text =
            format!("module demo;\n# comment\n@id(\"app.main\") fn main() -> i64 {{ {body} }}\n");
        let p = projection(&["suggest", "4096"], &text);
        assert_eq!(p["outcome"], "unsupported", "{body}: {p}");
        assert_eq!(p["edits"], serde_json::json!([]));
        assert!(p.get("candidate_sha256").is_none());
    }
    for count in [13, 128] {
        let many = format!(
            "module demo;\n{}@id(\"app.main\") fn main() -> i64 {{ 0 }}\n",
            "# comment\n".repeat(count)
        );
        let expected = many.replace("# comment", "// comment");
        let p = assert_checked_suggestion(&many, &expected);
        assert_eq!(p["edits"].as_array().unwrap().len(), count);
    }
    let many = format!(
        "module demo;\n{}@id(\"app.main\") fn main() -> i64 {{ 0 }}\n",
        "# comment\n".repeat(129)
    );
    let p = projection(&["suggest", "65536"], &many);
    assert_eq!(p["outcome"], "limit");
    assert_eq!(p["edits"], serde_json::json!([]));
}

#[test]
fn editor_buffer_suggest_numeric_record_fields() {
    let source = "module demo;\n@id(\"demo.point\") record Point { @id(\"demo.point.x\") x: u8, }\n@id(\"app.main\") fn main() -> i64 { let p = Point { x: 1 }; 0 }\n";
    let expected = source.replace("x: 1 }", "x: 1u8 }");
    let report = assert_checked_suggestion(source, &expected);
    assert_eq!(report["edits"][0][3], "SPX-T215");
    let multiple = "module demo;\n@id(\"demo.numbers\") record Numbers { @id(\"demo.a\") a: i32, @id(\"demo.b\") b: usize, }\n@id(\"app.main\") fn main() -> i64 { let p = Numbers { a: 12, b: 3 }; 0 }\n";
    // The declared usize field types its unsuffixed literal.
    let fixed = multiple.replace("a: 12,", "a: 12i32,");
    let report = assert_checked_suggestion(multiple, &fixed);
    assert_eq!(report["edits"].as_array().unwrap().len(), 1);
    let multiple = multiple.replace("b: usize", "b: i32");
    let fixed = multiple.replace("a: 12, b: 3", "a: 12i32, b: 3i32");
    let report = assert_checked_suggestion(&multiple, &fixed);
    assert_eq!(report["edits"].as_array().unwrap().len(), 2);
    let variant = "module demo;\n@id(\"demo.pick\") variant Pick { @id(\"demo.pick.some\") Some { @id(\"demo.pick.some.x\") x: i32, }, }\n@id(\"app.main\") fn main() -> i64 { let p = Pick::Some { x: 1 }; 0 }\n";
    let fixed = variant.replace("x: 1 }", "x: 1i32 }");
    assert_checked_suggestion(variant, &fixed);
    for value in ["256", "true", "1 + 2"] {
        let invalid = source.replace("x: 1 }", &format!("x: {value} }}"));
        let report = projection(&["suggest", "65536"], &invalid);
        assert_eq!(report["edits"], serde_json::json!([]), "{value}: {report}");
        assert_ne!(report["outcome"], "checked");
    }
}

#[test]
fn editor_buffer_explain_numeric_suffix_hints_respect_ranges() {
    for (number, expected) in [("255", "255u8"), ("256", "outside the `u8` range")] {
        let source = format!(
            "module demo;\n@id(\"app.main\") fn main() -> i64 {{ let x: u8 = {number}; 0 }}\n"
        );
        let page = projection(&["explain", "0", "65536"], &source);
        let row = page["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["code"] == "SPX-T232")
            .unwrap();
        assert!(row["help"].as_str().unwrap().contains(expected), "{row}");
        if number == "256" {
            assert!(!row["help"].as_str().unwrap().contains("256u8"));
        }
    }
    let source = "module demo;\n@id(\"app.main\") fn main() -> i64 { let x = 1u8; if x == 256 { 1 } else { 0 } }\n";
    let page = projection(&["explain", "0", "65536"], source);
    assert!(page["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["help"]
            .as_str()
            .is_some_and(|help| help.contains("outside the `u8` range"))));
}

#[test]
fn editor_buffer_explain_dialect_guidance_is_source_bound() {
    for (source, word) in [
        ("module demo;\ndata Shape = Circle\n", "data"),
        (
            "module demo;\n@id(\"app.main\") fn main() -> i64 { switch x { 0 } }\n",
            "switch",
        ),
        (
            "module demo;\n@id(\"app.main\") fn main() -> i64 { case x { 0 } }\n",
            "case",
        ),
    ] {
        let page = projection(&["explain", "0", "65536"], source);
        let row = &page["diagnostics"][0];
        let context = &row["dialect"];
        let start = context["start"].as_u64().unwrap() as usize;
        let end = context["end"].as_u64().unwrap() as usize;
        assert_eq!(&source[start..end], word);
        assert!(context["help"].as_str().is_some());
        let check = projection(&["check"], source);
        assert_eq!(row["code"], check["diagnostics"][0]["code"]);
        assert_eq!(row["start"], check["diagnostics"][0]["start"]);
    }
    let source = "module demo;\n// data Shape = Circle\n@id(\"app.main\") fn main() -> i64 { let switch = 1; switch }\n";
    let page = projection(&["explain", "0", "65536"], source);
    assert!(page["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row.get("dialect").is_none()));
}

#[test]
fn editor_buffer_suggest_does_not_batch_markers_inside_strings() {
    let source = "module demo;\n# prose\n@id(\"app.main\") fn main() -> i64 { let x = \"first\n# inside literal\nlast\"; 0 }\n";
    let expected = source.replacen("# prose", "// prose", 1);
    let report = assert_checked_suggestion(source, &expected);
    assert_eq!(report["edits"].as_array().unwrap().len(), 1);
}

#[test]
fn editor_buffer_checked_diagnostics_preserve_warnings_and_import_refusal() {
    let source =
        "module demo;\nfn helper() -> i64 { 7 }\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    let (_, warnings) = semaprax::check_with_diagnostics(source, "editor.spx").unwrap();
    let rows = projection(&["check"], source);
    assert!(!warnings.is_empty());
    assert_eq!(
        warnings.len(),
        rows["diagnostics"].as_array().unwrap().len()
    );
    for (warning, row) in warnings.iter().zip(rows["diagnostics"].as_array().unwrap()) {
        assert_eq!(warning.code, row["code"]);
        assert_eq!(warning.message.as_ref(), row["message"]);
    }
    let selected = r#"module result.fixture;
@id("result.host") interface Host permits {  } {
    @id("result.divide") import rust selected fn divide from "fixture::divide"
        effects {  } failure status "result.bridge";
}
@id("result.main") fn main() -> i64 { 0 }
"#;
    let errors = semaprax::check_with_diagnostics(selected, "editor.spx").unwrap_err();
    assert_eq!(errors[0].code, "SPX-B147");
    assert_eq!(
        semaprax::check(selected, "editor.spx").unwrap_err()[0].code,
        "SPX-B147"
    );
}

#[test]
fn editor_buffer_suggest_budget_and_preview_require_exact_bytes() {
    let old = "module demo;\n@id(\"app.main\") fn main() -> i64 { 42i64 }\n";
    let new = old.replace("42i64", "42");
    let o = invoke_args(&["suggest", "4096"], old.as_bytes());
    assert!(o.status.success());
    let len = o.stdout.len();
    assert_eq!(
        invoke_args(&["suggest", &len.to_string()], old.as_bytes()).stdout,
        o.stdout
    );
    let small = invoke_args(&["suggest", &(len - 1).to_string()], old.as_bytes());
    assert_eq!(small.status.code(), Some(1));
    assert!(small.stdout.is_empty());
    let (a, b) = (site_digest(old), site_digest(&new));
    for (before, after, source, exit) in [
        (&a, &b, new.as_str(), 1),
        (&b, &a, old, 1),
        (&a, &a, old, 1),
        (&b, &b, new.as_str(), 1),
        (&a, &b.to_uppercase(), old, 2),
    ] {
        let bad = invoke_args(&["preview", before, after], source.as_bytes());
        assert_eq!(bad.status.code(), Some(exit));
        assert!(bad.stdout.is_empty());
    }
    let big = invoke_args(&["suggest", "4096"], &vec![b' '; 256 * 1024 + 1]);
    assert_eq!(big.status.code(), Some(1));
    assert!(big.stdout.is_empty());
}

#[test]
fn editor_buffer_compact_source_reconstructs_and_replays() {
    let source = "// header 😀\r\nmodule demo;\r\n@id(\"app.main\") fn main() -> i64 {\r\n    let text = \"// not a comment\"; // keep trailing  \r\n    // keep inner\r\n    let n = 1;\r\n    n + 2\r\n}\r\n";
    let raw = invoke_args(&["compact-source-text", "65536"], source.as_bytes());
    assert!(raw.status.success(), "{raw:?}");
    let compact = std::str::from_utf8(&raw.stdout).unwrap();
    assert!(compact.len() < source.len());
    assert!(compact.contains("\"// not a comment\""));
    assert!(compact.contains("// keep trailing  \r\n"));
    assert!(compact.contains("// keep inner\r\n"));
    let wire = projection(&["compact-source-reversible", "65536"], source);
    assert_eq!(wire["source"], compact);
    assert_eq!(wire["candidate_sha256"], site_digest(compact));
    let mut restored = compact.to_owned();
    for edit in wire["reverse_edits"].as_array().unwrap().iter().rev() {
        let start = edit[0].as_u64().unwrap() as usize;
        let end = edit[1].as_u64().unwrap() as usize;
        restored.replace_range(start..end, edit[2].as_str().unwrap());
    }
    assert_eq!(restored, source);
    let view = projection(&["compact-source", "65536"], source);
    assert_eq!(view["source"], compact);
    assert!(view.get("reverse_edits").is_none());
    let replay = projection(
        &[
            "compact-source-replay",
            &site_digest(source),
            &site_digest(compact),
        ],
        source,
    );
    assert_eq!(replay["source"], compact);
    for (before, after) in [
        (site_digest("stale"), site_digest(compact)),
        (site_digest(source), site_digest("stale")),
    ] {
        let refused = invoke_args(
            &["compact-source-replay", &before, &after],
            source.as_bytes(),
        );
        assert!(!refused.status.success());
        assert!(refused.stdout.is_empty());
    }
}

#[test]
fn editor_buffer_compact_source_refuses_invalid_and_small_budgets() {
    let invalid = "module demo;\n@id(\"app.main\") fn main() -> i64 { false }\n";
    for op in [
        "compact-source",
        "compact-source-text",
        "compact-source-reversible",
    ] {
        let out = invoke_args(&[op, "65536"], invalid.as_bytes());
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    let valid = "module demo;\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    for op in [
        "compact-source",
        "compact-source-text",
        "compact-source-reversible",
    ] {
        let out = invoke_args(&[op, "1"], valid.as_bytes());
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn editor_buffer_explain_local_call_context_is_source_bound() {
    let source = "module demo;\n// 😀\n@id(\"demo.add\") fn add(first: i64, second: bool) -> i64 { first }\n@id(\"app.main\") fn main() -> i64 { add(1, 7) }\n";
    let page = projection(&["explain", "0", "65536"], source);
    let row = page["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "SPX-T205")
        .unwrap();
    let context = &row["context"];
    assert_eq!(context["kind"], "argument");
    assert_eq!(context["function_id"], "demo.add");
    assert_eq!(context["ordinal"], 2);
    assert_eq!(context["parameter_name"], "second");
    let start = context["parameter"][0].as_u64().unwrap() as usize;
    let end = context["parameter"][1].as_u64().unwrap() as usize;
    assert_eq!(&source[start..end], "second");
    let check = projection(&["check"], source);
    let original = check["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "SPX-T205")
        .unwrap();
    for key in ["code", "message", "severity", "start", "end"] {
        assert_eq!(row[key], original[key]);
    }
}

#[test]
fn editor_buffer_explain_local_arity_context() {
    for (arguments, missing, extra) in [
        ("1", vec![2], 0),
        ("1, true, 3", vec![], 1),
        ("", vec![1, 2], 0),
    ] {
        let source = format!("module demo;\n@id(\"demo.add\") fn add(first: i64, second: bool) -> i64 {{ first }}\n@id(\"app.main\") fn main() -> i64 {{ add({arguments}) }}\n");
        let page = projection(&["explain", "0", "65536"], &source);
        let row = page["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["code"] == "SPX-T204")
            .unwrap();
        let context = &row["context"];
        assert_eq!(context["kind"], "arity");
        assert_eq!(context["missing_ordinals"], serde_json::json!(missing));
        assert_eq!(context["extra_arguments"].as_array().unwrap().len(), extra);
        assert_eq!(context["parameters"].as_array().unwrap().len(), 2);
    }
}

#[test]
fn editor_buffer_explain_local_record_field_context() {
    let source = "module demo;\n@id(\"demo.point\") record Point { @id(\"demo.point.name\") name: bool, }\n@id(\"app.main\") fn main() -> i64 { let p = Point { name: 1 }; 0 }\n";
    let page = projection(&["explain", "0", "65536"], source);
    let row = page["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "SPX-T215")
        .unwrap();
    let context = &row["context"];
    assert_eq!(context["kind"], "field");
    assert_eq!(context["record_id"], "demo.point");
    assert_eq!(context["field_id"], "demo.point.name");
    let start = context["declaration"][0].as_u64().unwrap() as usize;
    let end = context["declaration"][1].as_u64().unwrap() as usize;
    assert!(source[start..end].contains("name: bool"));
}

#[test]
fn editor_buffer_explain_local_context_refuses_shadowing() {
    let source = "module demo;\n@id(\"demo.call\") fn call(a: i64) -> i64 { a }\n@id(\"app.main\") fn main() -> i64 { let call = 1; call(false) }\n";
    let page = projection(&["explain", "0", "65536"], source);
    assert!(page["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row.get("context").is_none()));
}

#[test]
fn editor_buffer_explain_local_nested_calls_use_inner_argument() {
    let source = "module demo;\n@id(\"demo.inner\") fn inner(value: bool) -> i64 { 1 }\n@id(\"demo.outer\") fn outer(value: i64) -> i64 { value }\n@id(\"app.main\") fn main() -> i64 { outer(inner(7)) }\n";
    let page = projection(&["explain", "0", "65536"], source);
    let row = page["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "SPX-T205")
        .unwrap();
    let context = &row["context"];
    assert_eq!(context["function_id"], "demo.inner");
    assert_eq!(context["ordinal"], 1);
    let a = context["call"][0].as_u64().unwrap() as usize;
    let b = context["call"][1].as_u64().unwrap() as usize;
    assert_eq!(&source[a..b], "inner(7)");
    let a = row["start"].as_u64().unwrap() as usize;
    let b = row["end"].as_u64().unwrap() as usize;
    assert_eq!(&source[a..b], "7");
}

#[test]
fn editor_buffer_explain_local_nested_record_field_identity() {
    let source = "module demo;\n@id(\"demo.inner\") record Inner { @id(\"demo.inner.value\") value: bool, }\n@id(\"demo.outer\") record Outer { @id(\"demo.outer.inner\") inner: Inner, @id(\"demo.outer.value\") value: bool, }\n@id(\"app.main\") fn main() -> i64 { let p = Outer { inner: Inner { value: 7 }, value: true }; 0 }\n";
    let page = projection(&["explain", "0", "65536"], source);
    let row = page["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "SPX-T215")
        .unwrap();
    assert_eq!(row["context"]["record_id"], "demo.inner");
    assert_eq!(row["context"]["field_id"], "demo.inner.value");
    let a = row["start"].as_u64().unwrap() as usize;
    let b = row["end"].as_u64().unwrap() as usize;
    assert_eq!(&source[a..b], "7");
}

#[test]
fn editor_buffer_explain_local_budget_omits_context_not_base_diagnostic() {
    let source = "module demo;\n@id(\"demo.add\") fn add(first: i64, second: bool) -> i64 { first }\n@id(\"app.main\") fn main() -> i64 { add(1, 7) }\n";
    let full = invoke_args(&["explain", "0", "65536"], source.as_bytes());
    assert!(full.status.success());
    let full_doc: Value = serde_json::from_slice(&full.stdout).unwrap();
    let full_row = &full_doc["projection"]["diagnostics"][0];
    assert!(full_row.get("context").is_some());
    let (mut lo, mut hi) = (1, full.stdout.len());
    while lo < hi {
        let middle = lo + (hi - lo) / 2;
        let out = invoke_args(&["explain", "0", &middle.to_string()], source.as_bytes());
        if out.status.success() {
            hi = middle;
        } else {
            assert!(out.stdout.is_empty());
            lo = middle + 1;
        }
    }
    let limited = invoke_args(&["explain", "0", &lo.to_string()], source.as_bytes());
    assert!(limited.status.success());
    let limited_doc: Value = serde_json::from_slice(&limited.stdout).unwrap();
    let limited_row = &limited_doc["projection"]["diagnostics"][0];
    assert!(limited_row.get("context").is_none());
    assert_eq!(limited_doc["source_sha256"], full_doc["source_sha256"]);
    for key in [
        "code", "message", "severity", "start", "end", "help", "from", "to", "excerpt",
    ] {
        assert_eq!(limited_row[key], full_row[key], "{key}");
    }
}

#[test]
fn editor_buffer_explain_local_ambiguity_and_source_drift() {
    let ambiguous = "module demo;\n@id(\"demo.a\") fn choose(value: bool) -> i64 { 0 }\n@id(\"demo.b\") fn choose(value: bool) -> i64 { 1 }\n@id(\"app.main\") fn main() -> i64 { choose(7) }\n";
    let page = projection(&["explain", "0", "65536"], ambiguous);
    assert_eq!(page["status"], "rejected");
    assert!(page["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row.get("context").is_none()));

    let source = "module demo;\n@id(\"demo.one\") fn one(value: bool) -> i64 { 0 }\n@id(\"app.main\") fn main() -> i64 { one(7) }\n";
    let changed = format!("// new line\n{source}");
    let original = invoke_args(&["explain", "0", "65536"], source.as_bytes());
    let modified = invoke_args(&["explain", "0", "65536"], changed.as_bytes());
    assert!(original.status.success() && modified.status.success());
    let before: Value = serde_json::from_slice(&original.stdout).unwrap();
    let after: Value = serde_json::from_slice(&modified.stdout).unwrap();
    assert_eq!(before["source_sha256"], site_digest(source));
    assert_eq!(after["source_sha256"], site_digest(&changed));
    assert_ne!(before["source_sha256"], after["source_sha256"]);
    let a = before["projection"]["diagnostics"][0]["context"]["call"][0]
        .as_u64()
        .unwrap();
    let b = after["projection"]["diagnostics"][0]["context"]["call"][0]
        .as_u64()
        .unwrap();
    assert_eq!(b - a, "// new line\n".len() as u64);
}

#[test]
fn editor_buffer_outline_mixed_declarations_are_ordered_and_bound() {
    let source = r#"module outline;
// 😀 names and spans are UTF-8 bytes
@id("outline.record") record Point { @id("outline.x") x: i64, }
@id("outline.choice") variant Choice { @id("outline.some") Some { @id("outline.value") value: i64, }, @id("outline.none") None, }
@id("outline.class") class Boxed { @id("outline.field") value: i64, @id("outline.get") fn get(self: Boxed) -> i64 { self.value } }
@id("outline.resource") resource Token { @id("outline.drop") drop trivial; }
@id("outline.protocol") protocol Readable { @id("outline.read") fn read(self: Self) -> i64; }
@id("outline.generic") fn identity<T>(value: T) -> T { value }
@id("main") fn main() -> i64 { 0 }
"#;
    let out = invoke("outline", source.as_bytes());
    assert!(out.status.success(), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["source_sha256"], site_digest(source));
    assert_eq!(doc["projection"]["schema"], "semaprax.outline.v1");
    let rows = doc["projection"]["declarations"].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r["kind"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["record", "variant", "class", "resource", "protocol", "function", "function"]
    );
    fn validate(rows: &[Value], source: &str, parent: (usize, usize)) {
        let mut last = parent.0;
        for row in rows {
            let start = row["start"].as_u64().unwrap() as usize;
            let end = row["end"].as_u64().unwrap() as usize;
            let ns = row["name_start"].as_u64().unwrap() as usize;
            let ne = row["name_end"].as_u64().unwrap() as usize;
            assert!(last <= start && start <= ns && ns < ne && ne <= end && end <= parent.1);
            assert_eq!(&source[ns..ne], row["name"].as_str().unwrap());
            validate(row["children"].as_array().unwrap(), source, (start, end));
            last = end;
        }
    }
    validate(rows, source, (0, source.len()));
    assert_eq!(rows[1]["children"][0]["children"][0]["kind"], "field");
    assert_eq!(rows[2]["children"][1]["kind"], "method");
    assert_eq!(rows[4]["children"][0]["kind"], "requirement");
    assert_eq!(invoke("outline", source.as_bytes()).stdout, out.stdout);
}

#[test]
fn editor_buffer_outline_refuses_unsupported_and_invalid_inputs() {
    for source in [
        r#"module bad; @id("api") interface Host permits {} {
            @id("api.call") import rust selected fn call from "fixture::call"
                effects {} failure status "api.bridge";
        } @id("main") fn main() -> i64 { 0 }"#,
        "module bad; fn main() -> i64 { 0 }",
        "module bad; @id(\"same\") fn a() -> i64 { 0 } @id(\"same\") fn main() -> i64 { 0 }",
        "module bad; @id(\"main\") fn main() -> i64 { true }",
        "module bad; @id(\"point\") record Point { x: i64, } @id(\"main\") fn main() -> i64 { 0 }",
        "module ;",
    ] {
        let out = invoke("outline", source.as_bytes());
        assert_eq!(out.status.code(), Some(1), "{source} {out:?}");
        assert!(out.stdout.is_empty());
    }
    assert_eq!(
        invoke_args(&["outline", "extra"], b"").status.code(),
        Some(2)
    );
    assert_eq!(
        invoke("outline", &vec![b' '; 262145]).status.code(),
        Some(1)
    );
    assert_eq!(invoke("outline", b"\xff").status.code(), Some(1));
}

#[test]
fn editor_buffer_outline_interface_import_has_checked_child() {
    let source = r#"module outline;
@id("token.type") resource Token { @id("token.drop") drop import "host.dispose"; }
@id("host.interface") interface Host permits {} {
    @id("host.dispose") import fn dispose(token: own Token) -> unit effects {} failure infallible consumes token always;
}
@id("main") fn main() -> i64 { 0 }
"#;
    let out = invoke("outline", source.as_bytes());
    assert!(out.status.success(), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let rows = doc["projection"]["declarations"].as_array().unwrap();
    let interface = rows.iter().find(|row| row["kind"] == "interface").unwrap();
    assert_eq!(interface["children"][0]["id"], "host.dispose");
    assert_eq!(interface["children"][0]["kind"], "import");
}

#[test]
fn editor_buffer_create_retains_checked_identities_and_exact_budget() {
    let draft = b"probe app\nfn clip(x:i64,limit:i64)->i64{if x>limit{limit}else{x}}\nfn main()->i64{clip(27,21)}\n";
    let expected = include_bytes!("../../benchmarks/cross-language-v1/thera/cases/clip.spx");
    let run = |budget: usize| invoke_args(&["create", &budget.to_string()], draft);
    let output = run(expected.len());
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(output.stdout, expected);
    let short = run(expected.len() - 1);
    assert_eq!(short.status.code(), Some(1));
    assert!(short.stdout.is_empty());
    let root = TempDir::new("editor-create");
    let path = root.join("output.spx");
    std::fs::write(&path, expected).unwrap();
    let graph = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("graph")
        .arg(&path)
        .output()
        .unwrap();
    assert!(graph.status.success(), "{graph:?}");
    let doc: Value = serde_json::from_slice(&graph.stdout).unwrap();
    let functions = doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["kind"] == "function")
        .collect::<Vec<_>>();
    assert_eq!(functions.len(), 2);
    for id in ["app.main", "app.clip"] {
        assert!(functions.iter().any(|n| n["id"] == id
            && n["persistent"] == true
            && n["identity_origin"] == "explicit"));
    }
    assert_eq!(doc["entrypoint"], "app.main");
    assert_eq!(std::fs::read(path).unwrap(), expected);
}

#[test]
fn editor_buffer_create_refuses_hidden_or_stale_identities_and_invalid_sources() {
    for input in [
        "module x;\n@id(\"old.entry\") fn main()->i64{0}",
        "m fresh\n@id(\"old.entry\")\nfn main()->i64{0}",
        "m fresh\nfn f()->i64{0}\nfn f()->i64{1}\nfn main()->i64{f()}",
        "m fresh\nfn f()->i64{0} fn main()->i64{1}",
        "m fresh\nfn f()->i64{0}\nrecord R {n:i64,}",
        "m fresh\nfn id<T>(n:T)->T{n}\nfn main()->i64{0}",
        "tools.math release.v1\nfn twice(x:i64)->i64{x+x}",
        "m core.other\nfn main()->i64{0}",
        "m fresh..x\nfn main()->i64{0}",
        "m fresh\nfn main()->i64{true}",
        "m fresh\nfn main()->i64{missing(0)}",
        "m fresh\n// fn hidden\nfn main()->i64{0}",
        "m fresh\n fn main()->i64{0}",
        "m  fresh\nfn main()->i64{0}",
        "m fresh\n",
    ] {
        let out = invoke_args(&["create", "8192"], input.as_bytes());
        assert_eq!(out.status.code(), Some(1), "{input} {out:?}");
        assert!(out.stdout.is_empty());
        assert_eq!(
            out.stderr,
            b"editor-buffer create refused draft or output budget\n"
        );
    }
    for args in [
        vec!["create"],
        vec!["create", "0"],
        vec!["create", "42", "file.spx"],
        vec!["create", "16777217"],
    ] {
        let out = invoke_args(&args, b"");
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn editor_buffer_create_checks_input_and_resource_bounds() {
    for bad in [
        vec![b' '; 65537],
        vec![0xff],
        format!(
            "m x\nfn main()->i64{{{}0{}}}",
            "(".repeat(65),
            ")".repeat(65)
        )
        .into_bytes(),
        format!(
            "m x\nfn main()->i64{{0}}\n{}",
            (0..64)
                .map(|i| format!("fn f{i}()->i64{{0}}\n"))
                .collect::<String>()
        )
        .into_bytes(),
    ] {
        let out = invoke_args(&["create", "8192"], &bad);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
    }
    let input = b"tools.math release.v1\nfn twice(x:i64)->i64{x+x}\nfn main()->i64{twice(21)}";
    let mut padded = input.to_vec();
    padded.resize(65536, b' ');
    let valid = invoke_args(&["create", "8192"], &padded);
    assert!(valid.status.success(), "{valid:?}");
    padded.push(b' ');
    let large = invoke_args(&["create", "8192"], &padded);
    assert_eq!(large.status.code(), Some(1));
    assert!(large.stdout.is_empty());
    let out = invoke_args(&["create", "8192"], input);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(out.stdout, valid.stdout);
    assert!(String::from_utf8(out.stdout)
        .unwrap()
        .contains("@id(\"release.v1.twice\")"));
}

#[test]
fn editor_buffer_suggest_call_before_negation_checks_the_whole_candidate() {
    let source = |body: &str| {
        format!(
            "module demo;\r\n// 📚\r\n\
             @id(\"demo.id\") fn id(b: bool) -> bool {{ b }}\r\n\
             @id(\"demo.flip\") fn flip(b: bool) -> bool {{ {body} }}\r\n\
             @id(\"app.main\") fn main() -> i64 {{ if flip(false) {{ 1 }} else {{ 0 }} }}\r\n"
        )
    };
    let before = source("id(id(b)) // é )\r\n    // !\r\n    !b");
    let at = before.find(" // é").unwrap();
    let after = source("id(id(b)); // é )\r\n    // !\r\n    !b");
    let report = assert_checked_suggestion(&before, &after);
    assert_eq!(report["rounds"], 1);
    assert_eq!(
        report["edits"],
        serde_json::json!([[at, at, ";", "SPX-P106"]])
    );

    for body in ["id!(b)", "id(b) !b", "b\n!b", "id(b)\n!1"] {
        let report = projection(&["suggest", "4096"], &source(body));
        assert_eq!(report["outcome"], "unsupported", "{body}: {report}");
        assert_eq!(report["edits"], serde_json::json!([]));
        assert!(report.get("candidate_sha256").is_none());
    }
    let comparison = projection(&["suggest", "4096"], &source("id(b)\n!= b"));
    assert_eq!(comparison["outcome"], "unchanged");
    assert_eq!(comparison["edits"], serde_json::json!([]));
}

#[test]
fn editor_buffer_suggest_call_typos_disambiguates_only_safe_local_ties() {
    use semaprax::interpreter::{interpret, InterpreterOptions};
    let template = concat!(
        "module demo;\n",
        "@id(\"demo.height\") fn height() -> i64 { 7 }\n",
        "@id(\"demo.weight\") fn weight(k: i64) -> i64 { k }\n",
        "@id(\"app.main\") fn main() -> i64 { deight(2) }\n",
    );
    let temp = TempDir::new("local spelling tie");
    let path = temp.join("demo.spx");
    for (call, name, value) in [("deight()", "height", "7"), ("deight(2)", "weight", "2")] {
        let source = template.replace("deight(2)", call);
        let candidate = source.replace("deight", name);
        let report = assert_checked_suggestion(&source, &candidate);
        let start = source.find("deight").unwrap();
        assert_eq!(
            report["edits"],
            serde_json::json!([[start, start + 6, name, "SPX-T203"]])
        );
        std::fs::write(&path, candidate).unwrap();
        let run = interpret(&path, "app.main", &[], &InterpreterOptions::default()).unwrap();
        let result: Value = serde_json::from_str(&run.envelope).unwrap();
        assert_eq!(result["payload"]["outcome"]["value"], value);
    }
    for source in [
        template.replace("height()", "height(x: i64)"),
        template.replace("deight(2)", "deight(2, 3)"),
        template.replace("weight(k: i64) -> i64", "weight<T>(k: T) -> T"),
        template.replace("deight(2)", "let weight = height; deight()"),
        template.replace("deight(2)", "let height = weight; deight(2)"),
        template
            .replace("deight(2)", "let weight = twice; deight(2)")
            .replace(
                "module demo;",
                "module demo; fn twice(n: i64) -> i64 { n + n }",
            ),
        template.replace("deight(2)", "deight(true)"),
        template.replace("deight(2)", "deight<i64>(2)"),
    ] {
        let report = projection(&["suggest", "4096"], &source);
        assert_eq!(report["outcome"], "unsupported", "{source}: {report}");
        assert_eq!(report["edits"], serde_json::json!([]));
        assert!(report.get("candidate_sha256").is_none());
    }
}
