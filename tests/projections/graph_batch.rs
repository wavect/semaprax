use crate::report_support::sha256_hex;
use crate::temp_dir::TempDir;
use std::io::Write;
use std::process::{Command, Output, Stdio};

const SAMPLE: &str = "module demo;\n@id(\"app.main\") fn main() -> i64 { 42 }\n";

fn batch(input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["graph", "--batch-json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn exact_graphs_preserve_order_source_identity_and_duplicates() {
    let root = TempDir::new("batch-graphs");
    let other = format!("// π 🪶\n{}", SAMPLE.replace("42", "43"));
    let sources = [other.as_str(), SAMPLE, other.as_str()];
    let mut input = serde_json::to_vec(&sources).unwrap();
    input.push(b'\n');
    let result = batch(&input);
    assert!(result.status.success(), "{:?}", result.stderr);
    assert!(result.stderr.is_empty());
    assert_eq!(result.stdout.last(), Some(&b'\n'));
    let doc: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(doc["schema"], "semaprax.graph-batch.v1");
    assert_eq!(doc["request"], sha256_hex(&input));
    assert_eq!(doc["items"].as_array().unwrap().len(), sources.len());
    for (i, s) in sources.iter().enumerate() {
        std::fs::write(root.join("snapshot.spx"), s).unwrap();
        let single = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(&*root)
            .args(["graph", "snapshot.spx"])
            .output()
            .unwrap();
        assert!(single.status.success());
        let item = &doc["items"][i];
        assert_eq!(item["index"], i);
        assert_eq!(item["source"], sha256_hex(s.as_bytes()));
        assert_eq!(item["graph"].as_str().unwrap().as_bytes(), single.stdout);
    }
    assert_eq!(batch(&input).stdout, result.stdout);
}

#[test]
fn rejected_late_source_never_writes_earlier_graphs() {
    for bad in ["not a module", &SAMPLE.replace("42", "false")] {
        let out = batch(&serde_json::to_vec(&[SAMPLE, bad]).unwrap());
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains("SPX-"));
    }
}

#[test]
fn bounds_and_envelope_are_checked_before_compilation() {
    for raw in [
        b"[]".as_slice(),
        b"{}",
        b"[1]",
        b"[\"x\"] []",
        b"[\"\xff\"]",
    ] {
        let out = batch(raw);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
    for items in [
        vec![SAMPLE.to_string(); 17],
        vec![" ".repeat((1 << 20) + 1)],
        vec![" ".repeat(1 << 20); 9],
    ] {
        let out = batch(&serde_json::to_vec(&items).unwrap());
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
    let out = batch(&vec![b' '; (10 << 20) + 1]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(batch(&serde_json::to_vec(&[SAMPLE; 16]).unwrap())
        .status
        .success());
}
