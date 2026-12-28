use super::{check_input, cli, edit_hash, Command, Value};
use serde_json::json;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;

const GOOD: &str = "module demo;\n// é🙂\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
const WARN: &str =
    "module demo;\nfn unused() -> i64 { 1 }\n@id(\"app.main\") fn main() -> i64 { 0 }\n";

fn summary_from_brief(reply: &[u8]) -> Value {
    let v: Value = serde_json::from_slice(reply).unwrap();
    let rows = &v.as_array().unwrap()[1..];
    let errors = rows.iter().filter(|row| row[0] == "error").count();
    match rows
        .iter()
        .find(|row| row[0] == "error")
        .or_else(|| rows.first())
    {
        Some(row) => json!([errors, rows.len() - errors, row[1], row[2]]),
        None => json!([]),
    }
}

#[test]
fn edit_summary_counts_every_row_and_flushes_every_reconstruction() {
    let mut dense = GOOD.to_owned();
    for index in 0..64 {
        writeln!(dense, "@id(\"f{index}\") fn f{index}() -> i64 {{ true }}").unwrap();
    }
    let changed = dense.replace("true", "false");
    let mixed = WARN.replace("{ 0 }", "{ missing }");
    let sources = [GOOD, WARN, &mixed, "?", &dense, &changed, GOOD];
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["check", "--edits-json", "--summary"])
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
    let mut wire = String::new();
    let mut replies = String::new();
    for (i, source) in sources.iter().enumerate() {
        let frame = if i == 0 {
            json!([source])
        } else {
            let prev = sources[i - 1];
            json!([edit_hash(prev), 0, prev.len(), source])
        };
        writeln!(wire, "{frame}").unwrap();
        writeln!(input, "{frame}").unwrap();
        let line = recv
            .recv_timeout(Duration::from_secs(30))
            .unwrap_or_else(|_| {
                let _ = child.kill();
                let _ = child.wait();
                panic!("edit summary was not flushed")
            });
        writeln!(replies, "{line}").unwrap();
    }
    drop(input);
    assert_eq!(child.wait().unwrap().code(), Some(1));
    reader.join().unwrap();
    assert!(recv.try_recv().is_err());
    let brief = check_input(&["--edits-json"], wire.as_bytes());
    assert_eq!(brief.status.code(), Some(1));
    let expected: Vec<_> = brief
        .stdout
        .strip_suffix(b"\n")
        .unwrap()
        .split(|&byte| byte == b'\n')
        .map(summary_from_brief)
        .collect();
    assert_eq!(expected.len(), sources.len());
    assert_eq!(expected[0], json!([]));
    assert_eq!(expected[1][0], 0);
    assert!(expected[1][1].as_u64().unwrap() > 0);
    assert!(expected[2][0].as_u64().unwrap() > 0);
    assert_eq!(expected[4][0], 64);
    assert_eq!(expected[6], json!([]));
    let summary: String = expected.iter().map(|row| format!("{row}\n")).collect();
    assert_eq!(replies, summary);
    assert!(replies.len() < brief.stdout.len());
    eprintln!(
        "OPT3312 frames={} request={} brief={} summary={}",
        sources.len(),
        wire.len(),
        brief.stdout.len(),
        replies.len()
    );
}

#[test]
fn edit_summary_preserves_multi_recovery_and_stops_before_stale_or_invalid_frames() {
    let options = ["--edits-json", "--multi", "--summary"];
    let at = GOOD.find("{ 0 }").unwrap() + 2;
    let pos = GOOD.find('é').unwrap();
    let bad = GOOD.replace('é', "文").replace("{ 0 }", "{ missing }");
    let next = json!([
        edit_hash(GOOD),
        [[pos, pos + 2, "文"], [at, at + 1, "missing"]]
    ]);
    let repair = json!([edit_hash(&bad), [[0, bad.len(), GOOD]]]);
    let initial = format!("{}\n", json!([GOOD]));
    let wire = format!("{initial}{next}\n{repair}\n");
    let out = check_input(&options, wire.as_bytes());
    assert_eq!(out.status.code(), Some(1));
    let triage = check_input(&["--triage-json"], json!([bad]).to_string().as_bytes());
    let parsed: Value = serde_json::from_slice(&triage.stdout).unwrap();
    let row = json!(&parsed["runs"][0].as_array().unwrap()[1..]);
    assert!(row[0].as_u64().unwrap() > 0);
    assert_eq!(out.stdout, format!("[]\n{row}\n[]\n").as_bytes());
    for last in [repair, json!([edit_hash(GOOD), [[pos + 1, pos + 2, ""]]])] {
        let refused = check_input(&options, format!("{wire}{last}\n").as_bytes());
        assert_eq!(refused.status.code(), Some(2));
        assert_eq!(refused.stdout, out.stdout);
    }
    for flags in [
        ["--summary", "--full"],
        ["--full", "--summary"],
        ["--summary", "--multi"],
        ["--summary", "--summary"],
    ] {
        assert!(cli(&["check", "--edits-json", flags[0], flags[1]], 2)
            .stdout
            .is_empty());
    }
    let warning = check_input(&options, format!("{}\n", json!([WARN])).as_bytes());
    assert_eq!(warning.status.code(), Some(0));
    assert!(warning.stdout.starts_with(b"[0,"));
}
