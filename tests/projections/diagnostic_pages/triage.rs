use super::{batch_check, check_input, Value};
use serde_json::json;
use sha2::{Digest, Sha256};

const GOOD: &str = "module demo;\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
const WARN: &str =
    "module demo;\nfn unused() -> i64 { 1 }\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
const ERR: &str = "module demo;\n// é\n@id(\"app.main\") fn main() -> i64 { missing + wrong }\n";

fn check_against_full(raw: &[u8]) -> Value {
    let full = batch_check(raw);
    let output = check_input(&["--triage-json"], raw);
    assert_eq!(output.status.code(), full.status.code());
    assert!(output.stderr.is_empty());
    assert!(output.stdout.ends_with(b"\n"));
    let data: Value = serde_json::from_slice(&full.stdout).unwrap();
    let mut runs = Vec::<Vec<Value>>::new();
    for item in data["items"].as_array().unwrap() {
        let rows: Vec<_> = item["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["status"] != "verified")
            .collect();
        let errors = rows.iter().filter(|d| d["severity"] == "error").count();
        let warnings = rows.iter().filter(|d| d["severity"] == "warning").count();
        assert_eq!(rows.len(), errors + warnings);
        let mut run = vec![json!(1)];
        if let Some(first) = rows
            .iter()
            .find(|r| r["severity"] == "error")
            .or_else(|| rows.first())
        {
            let loc = &first["location"];
            let span = (!loc.is_null()).then(|| json!([loc["start"], loc["end"]]));
            run.extend([
                json!(errors),
                json!(warnings),
                first["code"].clone(),
                json!(span),
            ]);
        }
        if let Some(last) = runs.last_mut() {
            if last[1..] == run[1..] {
                last[0] = json!(last[0].as_u64().unwrap() + 1);
                continue;
            }
        }
        runs.push(run);
    }
    let digest = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(raw))
    );
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        reply,
        json!({"schema":"semaprax.check-triage.v1","request":digest,"runs":runs})
    );
    reply
}

#[test]
fn check_batch_triage_exact_bytes_counts_warning_and_unicode_positions() {
    let changed = GOOD.replace("0", "7");
    let mixed = WARN.replace("{ 0 }", "{ missing }");
    let mut raw =
        serde_json::to_vec(&[GOOD, &changed, WARN, WARN, ERR, ERR, "?", &mixed, GOOD]).unwrap();
    let a = check_against_full(&raw);
    assert_eq!(a["runs"][0], json!([2]));
    assert_eq!(a["runs"][1][0], 2);
    assert_ne!(a["runs"][1][2], 0);
    assert_eq!(a["runs"][2][0], 2);
    assert_ne!(a["runs"][2][1], 0);
    raw.push(b' ');
    let b = check_against_full(&raw);
    assert_eq!(a["runs"], b["runs"]);
    assert_ne!(a["request"], b["request"]);
    assert_eq!(
        check_against_full(&serde_json::to_vec(&[GOOD; 32]).unwrap())["runs"],
        json!([[32]])
    );
}

#[test]
fn check_batch_triage_rejects_invalid_envelopes_and_mixed_modes() {
    for input in [
        b"[]".to_vec(),
        b"[1]".to_vec(),
        b"{}".to_vec(),
        vec![255],
        serde_json::to_vec(&[GOOD; 33][..]).unwrap(),
        serde_json::to_vec(&["x".repeat((256 << 10) + 1)]).unwrap(),
        vec![b' '; (1 << 20) + 1],
    ] {
        let out = check_input(&["--triage-json"], &input);
        assert!(out.stdout.is_empty());
        assert_eq!(out.status.code(), Some(2));
    }
    for args in [
        &["--triage-json", "--verdict-json"][..],
        &["--session-json", "--editor-json", "--triage-json"],
        &["--session-json", "--triage-json", "--full"],
    ] {
        let out = check_input(args, b"[\"x\"]\n");
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn check_batch_triage_session_preserves_status_and_complete_frames() {
    let args = ["--session-json", "--triage-json"];
    let mut request = Vec::new();
    let mut expected = Vec::new();
    for src in [WARN, ERR, GOOD] {
        let frame = serde_json::to_vec(&[src]).unwrap();
        request.extend_from_slice(&frame);
        request.push(b'\n');
        expected.extend(check_input(&["--triage-json"], &frame).stdout);
    }
    let out = check_input(&args, &request);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(out.stdout, expected);
    for broken in [b"[\"x\"]".as_slice(), b"{}\n", b"[\"x\"]\r\n"] {
        let out = check_input(&args, &[request.as_slice(), broken].concat());
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(out.stdout, expected);
    }
}
