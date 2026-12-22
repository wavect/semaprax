//! Byte-for-byte parity with fresh editor snapshots, including live drift.
use super::overlay_project;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

fn command(root: &Path, wide: bool, session: bool) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    cmd.current_dir(root)
        .args(["check", "semaprax.toml", "--editor-project"]);
    if session {
        cmd.arg("--session");
    }
    if wide {
        cmd.arg("--wide");
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

fn once(root: &Path, wide: bool, overlay: Option<&Value>, revision: Option<&str>) -> String {
    let mut cmd = command(root, wide, false);
    if overlay.is_some() {
        cmd.arg("--overlay");
    }
    if let Some(rev) = revision {
        cmd.args(["--if-revision", rev]);
    }
    let mut child = cmd.arg("--json").spawn().unwrap();
    if let Some(request) = overlay {
        writeln!(child.stdin.take().unwrap(), "{request}").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.stderr.is_empty(), "{out:?}");
    let status = serde_json::from_slice::<Value>(&out.stdout).unwrap()["status"].clone();
    assert_eq!(out.status.code(), Some(i32::from(status == "rejected")));
    String::from_utf8(out.stdout).unwrap()
}

struct Editor {
    child: Child,
    reader: Receiver<String>,
}
impl Editor {
    fn new(root: &Path, wide: bool) -> Self {
        let mut child = command(root, wide, true).arg("--json").spawn().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (sender, reader) = mpsc::channel();
        std::thread::spawn(move || loop {
            let mut line = String::new();
            if output.read_line(&mut line).unwrap() == 0 || sender.send(line).is_err() {
                break;
            }
        });
        Self { child, reader }
    }
    fn raw(&mut self, query: &str) -> String {
        let input = self.child.stdin.as_mut().unwrap();
        writeln!(input, "{query}").unwrap();
        input.flush().unwrap();
        // Keep stdin open so a response buffered until EOF fails this test.
        let line = self.reader.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(line.ends_with('\n'));
        line
    }
    fn send(&mut self, query: Value) -> String {
        self.raw(&query.to_string())
    }
    fn refusal(&mut self, query: Value, reason: &str) {
        let response = self.send(query);
        assert_eq!(
            serde_json::from_str::<Value>(&response).unwrap(),
            json!({"schema":"semaprax.editor-project-session.v1","status":"refused","reason":reason})
        );
    }
    fn finish(mut self, status: i32) {
        drop(self.child.stdin.take());
        assert_eq!(self.child.wait().unwrap().code(), Some(status));
        assert!(self.reader.recv_timeout(Duration::from_secs(2)).is_err());
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn standard_and_wide_polls_and_reopen_equal_one_shot_bytes() {
    let root = overlay_project();
    for wide in [false, true] {
        let full = once(&root, wide, None, None);
        let report: Value = serde_json::from_str(&full).unwrap();
        let revision = report["project_revision"].as_str().unwrap();
        let unchanged = once(&root, wide, None, Some(revision));
        let mut live = Editor::new(&root, wide);
        let poll = json!({"op":"base","if_revision":revision});
        assert_eq!(live.send(json!({"op":"base"})), full);
        assert_eq!(live.send(poll.clone()), unchanged);
        assert_eq!(live.send(poll.clone()), unchanged);
        assert_eq!(
            live.send(json!({"op":"base","if_revision":format!("sha256:{}","0".repeat(64))})),
            full
        );
        assert_eq!(live.send(json!({"op":"reopen"})), full);
        assert_eq!(live.send(poll), unchanged);
        live.finish(0);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn independent_unsaved_candidates_match_one_shot_after_rejection() {
    let root = overlay_project();
    let core = fs::read_to_string(root.join("src/core.spx")).unwrap();
    let app = fs::read_to_string(root.join("src/app.spx")).unwrap();
    for wide in [false, true] {
        let disk = once(&root, wide, None, None);
        let base: Value = serde_json::from_str(&disk).unwrap();
        let request = |path: &str, text: &str| {
            json!({
            "schema":if wide{"semaprax.project-overlay.v2"}else{"semaprax.project-overlay.v1"},
            "base_revision":base["base_revision"],"overlays":[{"path":path,"source":text}]})
        };
        let first = request(
            "src/core.spx",
            &core.replace("left + right", "left - right"),
        );
        let bad = request(
            "src/core.spx",
            &core.replace("calculator.add", "calculator.sum"),
        );
        let next = request(
            "src/app.spx",
            &app.replace("multiply(6, 7)", "multiply(6, 8)"),
        );
        let expected = once(&root, wide, Some(&first), None);
        let invalid = once(&root, wide, Some(&bad), None);
        let recovered = once(&root, wide, Some(&next), None);
        let candidate: Value = serde_json::from_str(&expected).unwrap();
        let hit = wide.then(|| {
            once(
                &root,
                true,
                Some(&first),
                candidate["project_revision"].as_str(),
            )
        });
        let mut live = Editor::new(&root, wide);
        assert_eq!(live.send(first.clone()), expected);
        if let Some(hit) = hit {
            assert_eq!(live.send(json!({"op":"overlay","request":first,"if_revision":candidate["project_revision"]})),hit);
        }
        assert_eq!(live.send(bad), invalid);
        assert_eq!(live.send(next), recovered);
        assert_eq!(live.send(first), expected);
        assert_eq!(live.send(request("src/core.spx", &core)), disk);
        assert_eq!(live.send(json!({"op":"base"})), disk);
        live.finish(1);
    }
    assert_eq!(fs::read_to_string(root.join("src/core.spx")).unwrap(), core);
    assert_eq!(fs::read_to_string(root.join("src/app.spx")).unwrap(), app);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn same_length_source_drift_invalidates_every_hit_until_reopen() {
    let root = overlay_project();
    let path = root.join("src/core.spx");
    let source = fs::read_to_string(&path).unwrap();
    let changed = source.replace("left + right", "left - right");
    assert_eq!(source.len(), changed.len());
    let mut live = Editor::new(&root, false);
    let initial: Value = serde_json::from_str(&live.send(json!({"op":"base"}))).unwrap();
    let poll = json!({"op":"base","if_revision":initial["base_revision"]});
    fs::write(&path, &changed).unwrap();
    live.refusal(poll.clone(), "authentication_failed");
    live.refusal(poll.clone(), "reopen_required");
    let reopened = live.send(json!({"op":"reopen"}));
    let now: Value = serde_json::from_str(&reopened).unwrap();
    assert_ne!(now["project_revision"], initial["project_revision"]);
    assert_eq!(now["sources"][1]["source"], changed);
    assert_eq!(live.send(poll), reopened);
    live.finish(1);
    assert_eq!(once(&root, false, None, None), reopened);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_and_replaced_manifest_never_return_cached_snapshots() {
    let root = overlay_project();
    let path = root.join("semaprax.toml");
    let original = fs::read_to_string(&path).unwrap();
    let mut live = Editor::new(&root, true);
    let disk = live.send(json!({"op":"base"}));
    fs::remove_file(&path).unwrap();
    live.refusal(json!({"op":"base"}), "authentication_failed");
    live.refusal(json!({"op":"reopen"}), "authentication_failed");
    fs::write(
        &path,
        original.replace("name = \"calculator\"", "name = \"replacement\""),
    )
    .unwrap();
    live.refusal(json!({"op":"base"}), "reopen_required");
    let renewed = live.send(json!({"op":"reopen"}));
    assert_ne!(renewed, disk);
    live.finish(1);
    assert_eq!(once(&root, true, None, None), renewed);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn malformed_or_untrusted_requests_are_recoverable_without_authority() {
    let root = overlay_project();
    let mut live = Editor::new(&root, false);
    let full = live.send(json!({"op":"base"}));
    let revision = serde_json::from_str::<Value>(&full).unwrap()["base_revision"].clone();
    for bad in [
        json!({"op":"base","if_revision":null}),
        json!(["base"]),
        json!({"op":"reopen","manifest":"../project/semaprax.toml"}),
        json!({"op":"base","if_revision":"sha256:abcd"}),
        json!({"op":"unknown"}),
        json!({"op":"reopen","if_revision":revision}),
    ] {
        live.refusal(bad, "invalid_request");
    }
    for line in ["{", r#"{"op":"base","op":"reopen"}"#] {
        assert!(live.raw(line).contains("invalid_request"));
    }
    live.refusal(
        json!({"schema":"semaprax.project-overlay.v1","base_revision":revision,
        "overlays":[{"path":"../src/core.spx","source":"bad"}]}),
        "not_authored_source",
    );
    live.refusal(json!({"schema":"semaprax.project-overlay.v1","base_revision":format!("sha256:{}","0".repeat(64)),
        "overlays":[{"path":"src/core.spx","source":"bad"}]}),"stale_base");
    assert_eq!(live.send(json!({"op":"base"})), full);
    live.finish(1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn session_line_and_frame_budgets_are_hard_limits() {
    let root = overlay_project();
    for (bytes, rows) in [
        (Vec::new(), 0),
        (b"{}".to_vec(), 0),
        (b"{}\r\n".to_vec(), 0),
        (vec![b' '; (1 << 20) + 1], 0),
        (b"{}\n".repeat(65), 64),
    ] {
        let mut child = command(&root, false, true).arg("--json").spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let writer = std::thread::spawn(move || stdin.write_all(&bytes));
        let out = child.wait_with_output().unwrap();
        writer.join().unwrap().unwrap();
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert_eq!(out.stdout.iter().filter(|&&b| b == b'\n').count(), rows);
        assert!(!out.stderr.is_empty());
    }
    fs::remove_dir_all(root).unwrap();
}
