//! One-shot in-memory editor projections over exact stdin bytes.
use crate::temp_dir::TempDir;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::process::{Command, Stdio};

fn invoke(op: &str, bytes: &[u8]) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["editor-buffer", op])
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
