use super::{overlay_input, overlay_project, overlay_report, overlay_source};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

fn start(root: &Path, compare: bool) -> Child {
    start_mode(root, compare, false)
}

fn start_mode(root: &Path, compare: bool, brief: bool) -> Child {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    cmd.current_dir(root)
        .args(["check", "semaprax.toml", "--overlay-session"]);
    if compare {
        cmd.arg("--compare-cold");
    }
    if brief {
        cmd.arg("--brief");
    }
    cmd.arg("--json")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

struct Session {
    child: Child,
    responses: Receiver<String>,
    base: Value,
    current: Value,
    frame: usize,
}

impl Session {
    fn open(root: &Path, compare: bool) -> Self {
        Self::open_mode(root, compare, false)
    }

    fn open_mode(root: &Path, compare: bool, brief: bool) -> Self {
        let base = overlay_input(root, json!([]))["base_revision"].clone();
        let mut child = start_mode(root, compare, brief);
        let stdout = child.stdout.take().unwrap();
        let (sender, responses) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            responses,
            current: base.clone(),
            base,
            frame: 0,
        }
    }

    fn request(&self, overlays: Value, close: Value) -> Value {
        json!({"schema":"semaprax.project-overlay-session.v1","base_revision":self.base,
            "expected_revision":self.current,"overlays":overlays,"close":close})
    }

    fn patch(&self, edits: Value) -> Value {
        json!({"schema":"semaprax.project-overlay-session.v2","base_revision":self.base,
            "expected_revision":self.current,"patches":[{"path":"src/core.spx","edits":edits}]})
    }

    fn raw(&mut self, request: &Value) -> String {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        // Keep stdin open. Buffering until EOF would deadlock an editor.
        let line = self
            .responses
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
        assert!(line.ends_with('\n'));
        line
    }

    fn send(&mut self, request: &Value) -> Value {
        let line = self.raw(request);
        let row: Value = serde_json::from_str(&line).unwrap();
        self.frame += 1;
        assert_eq!(row["schema"], "semaprax.project-overlay-session-report.v1");
        if row["reason"] != "authentication_failed" {
            assert_eq!(row["frame"], self.frame);
            assert_eq!(row["base_revision"], self.base);
            assert_eq!(row["previous_revision"], self.current);
            assert_eq!(row.get("seed_work").is_some(), self.frame == 1);
            if row["status"] == "verified" {
                self.current = row["revision"].clone();
            } else {
                assert_eq!(row["revision"], self.current);
                assert!(row.get("graph").is_none());
            }
        }
        row
    }

    fn apply(&mut self, overlays: Value, close: Value) -> Value {
        let req = self.request(overlays, close);
        self.send(&req)
    }

    fn finish(mut self, status: i32) {
        drop(self.child.stdin.take());
        let exit = self.child.wait().unwrap();
        assert_eq!(exit.code(), Some(status));
        assert!(self.responses.recv_timeout(Duration::from_secs(5)).is_err());
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn edits_compose_and_closing_a_single_buffer_preserves_the_other() {
    let root = overlay_project();
    let core = fs::read_to_string(root.join("src/core.spx")).unwrap();
    let app = fs::read_to_string(root.join("src/app.spx")).unwrap();
    let provider =
        json!({"path":"src/core.spx","source":core.replace("left + right","left - right")});
    let caller =
        json!({"path":"src/app.spx","source":app.replace("multiply(6, 7)","multiply(6, 8)")});
    let joint = overlay_input(&root, json!([provider, caller]));
    let oracle = overlay_report(&root, &joint, false, 0);
    let mut live = Session::open(&root, true);
    let first = live.apply(json!([provider]), json!([]));
    assert_eq!(first["status"], "verified", "{first}");
    assert_eq!(first["active"], json!(["src/core.spx"]));
    assert_eq!(first["seed_work"]["modules_parsed"], 3);
    assert_eq!(first["work"]["modules_parsed"], 1);
    assert_eq!(
        first["dependencies"]["base"]["direct"],
        json!(["src/app.spx", "src/tests.spx"])
    );
    let second = live.apply(json!([caller]), json!([]));
    assert_eq!(second["active"], json!(["src/app.spx", "src/core.spx"]));
    assert_eq!(second["changed"], json!(["src/app.spx"]));
    assert_eq!(second["invalidated_sources"], second["changed"]);
    assert_eq!(second["work"]["modules_reused"], 2);
    assert_eq!(second["dependencies"]["base"]["direct"], json!([]));
    assert_eq!(second["graph"], oracle["graph"]);
    let one = live.apply(json!([]), json!(["src/app.spx"]));
    assert_eq!(one["revision"], first["revision"]);
    assert_eq!(one["graph"], first["graph"]);
    let closed = live.apply(json!([]), json!(["src/core.spx"]));
    assert_eq!(closed["revision"], live.base);
    assert_eq!(closed["active"], json!([]));
    for row in [first, second, one, closed] {
        assert_eq!(row["cold"]["matched"], true);
        assert_eq!(row["cold"]["work"]["modules_parsed"], 3);
    }
    live.finish(0);
    assert_eq!(fs::read_to_string(root.join("src/core.spx")).unwrap(), core);
    assert_eq!(fs::read_to_string(root.join("src/app.spx")).unwrap(), app);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rejected_api_edits_retain_the_last_accepted_cache_and_allow_joint_repair() {
    let root = overlay_project();
    let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();
    let core = read("src/core.spx");
    let mut live = Session::open(&root, true);
    let good = live.apply(
        json!([{"path":"src/core.spx","source":core.replace("left + right","left - right")}]),
        json!([]),
    );
    let provider = overlay_source(
        &core
            .replace(
                "fn add(left: i64, right: i64)",
                "fn add(left: i64, right: i64, extra: i64)",
            )
            .replace("left + right", "left + right + extra"),
    );
    let bad = live.apply(
        json!([{"path":"src/core.spx","source":provider}]),
        json!([]),
    );
    assert_eq!(bad["status"], "rejected", "{bad}");
    assert_eq!(bad["cold"]["matched"], true);
    assert_eq!(bad["active"], good["active"]);
    assert_eq!(bad["revision"], good["revision"]);
    let replay = live.apply(json!([]), json!([]));
    assert_eq!(replay["graph"], good["graph"]);
    assert_eq!(replay["changed"], json!([]));
    assert_eq!(replay["work"]["modules_parsed"], 0);
    assert_eq!(replay["work"]["checked_HIR_reused"], 3);
    let app =
        overlay_source(&read("src/app.spx").replace("divide(4, 2), 2))", "divide(4, 2), 2), 0)"));
    let tests = overlay_source(&read("src/tests.spx").replace("add(19, 23)", "add(19, 23, 0)"));
    let fixed = live.apply(
        json!([
            {"path":"src/app.spx","source":app},{"path":"src/core.spx","source":provider},
            {"path":"src/tests.spx","source":tests}
        ]),
        json!([]),
    );
    assert_eq!(fixed["status"], "verified", "{fixed}");
    assert_eq!(fixed["cold"]["matched"], true);
    let partial = live.apply(json!([]), json!(["src/core.spx"]));
    assert_eq!(partial["status"], "rejected");
    assert_eq!(partial["active"], fixed["active"]);
    let complete = live.apply(json!([]), fixed["active"].clone());
    assert_eq!(complete["revision"], live.base);
    assert_eq!(complete["active"], json!([]));
    live.finish(1);
    assert_eq!(read("src/core.spx"), core);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn stale_ambiguous_and_unknown_frames_never_mutate_state() {
    let root = overlay_project();
    let mut live = Session::open(&root, false);
    let core = fs::read_to_string(root.join("src/core.spx"))
        .unwrap()
        .replace("left + right", "left - right");
    let row = json!({"path":"src/core.spx","source":core});
    let old = live.request(json!([row]), json!([]));
    let valid = live.send(&old);
    assert_eq!(valid["status"], "verified");
    assert_ne!(valid["revision"], live.base);
    assert_eq!(live.send(&old)["reason"], "stale_revision");
    let mut stale = live.request(json!([]), json!([]));
    stale["base_revision"] = valid["revision"].clone();
    assert_eq!(live.send(&stale)["reason"], "stale_base");
    for (edits, close, reason) in [
        (json!([row, row]), json!([]), "ambiguous_edit"),
        (json!([row]), json!(["src/core.spx"]), "ambiguous_edit"),
        (
            json!([]),
            json!(["src/core.spx", "src/core.spx"]),
            "ambiguous_edit",
        ),
        (json!([]), json!(["../escape.spx"]), "not_authored_source"),
        (
            json!([["src/core.spx", "bad"]]),
            json!([]),
            "invalid_request",
        ),
    ] {
        let refused = live.apply(edits, close);
        assert_eq!(refused["reason"], reason);
        assert_eq!(refused["active"], valid["active"]);
    }
    assert_eq!(
        live.send(&json!({"unexpected":1}))["reason"],
        "invalid_request"
    );
    let replay = live.apply(json!([]), json!([]));
    assert_eq!(replay["work"]["modules_parsed"], 0);
    assert_eq!(replay["graph"], valid["graph"]);
    assert!(replay["cold"].is_null());
    live.finish(1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn held_disk_drift_is_terminal_and_does_not_expose_a_candidate() {
    let root = overlay_project();
    let mut live = Session::open(&root, false);
    let accepted = live.apply(json!([]), json!([]));
    assert_eq!(accepted["status"], "verified");
    let file = root.join("src/core.spx");
    let source = fs::read_to_string(&file).unwrap();
    let edited = source.replace("left + right", "left - right");
    fs::write(&file, &edited).unwrap();
    let refused = live.apply(json!([{"path":"src/core.spx","source":source}]), json!([]));
    assert_eq!(refused["reason"], "authentication_failed", "{refused}");
    for key in ["revision", "graph", "work", "active", "changed"] {
        assert!(refused.get(key).is_none());
    }
    live.finish(1);
    assert_eq!(fs::read_to_string(&file).unwrap(), edited);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn framing_requires_lf_and_enforces_frame_size_and_count() {
    let root = overlay_project();
    for (bytes, lines) in [
        (Vec::new(), 0),
        (b"{}".to_vec(), 0),
        (b"{}\r\n".to_vec(), 0),
        (vec![b' '; (1 << 20) + 1], 0),
        (b"{}\n".repeat(65), 64),
    ] {
        let mut child = start(&root, false);
        // Keep draining replies during the 65-frame case, even with small OS pipes.
        let mut stdin = child.stdin.take().unwrap();
        let writer = std::thread::spawn(move || stdin.write_all(&bytes));
        let out = child.wait_with_output().unwrap();
        writer.join().unwrap().unwrap();
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert_eq!(out.stdout.iter().filter(|&&b| b == b'\n').count(), lines);
        assert!(!out.stderr.is_empty());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn patch_original_offsets_mix_with_full_replacements_and_closes() {
    let root = overlay_project();
    let core = fs::read_to_string(root.join("src/core.spx")).unwrap();
    let app = fs::read_to_string(root.join("src/app.spx"))
        .unwrap()
        .replace("multiply(6, 7)", "multiply(6, 8)");
    let plus = core.find('+').unwrap();
    let minus = core.find("left - right").unwrap() + 5;
    let changed = core.replacen('+', "-", 1).replacen(
        "left - right\n}\n\n@id(\"calculator.multiply",
        "left + right\n}\n\n@id(\"calculator.multiply",
        1,
    );
    let oracle = overlay_input(
        &root,
        json!([{"path":"src/core.spx","source":changed},{"path":"src/app.spx","source":app}]),
    );
    let expected = overlay_report(&root, &oracle, true, 0);
    let mut live = Session::open(&root, true);
    let mut delta = live.patch(json!([[plus, "+", "-"], [minus, "-", "+"]]));
    delta["overlays"] = json!([{"path":"src/app.spx","source":app}]);
    let row = live.send(&delta);
    assert_eq!(row["graph"], expected["graph"], "{row}");
    assert_eq!(row["active"], json!(["src/app.spx", "src/core.spx"]));
    assert_eq!(row["cold"]["matched"], true);
    let mut restore = live.patch(json!([[plus, "-", "+"], [minus, "+", "-"]]));
    restore["close"] = json!(["src/app.spx"]);
    let restored = live.send(&restore);
    assert_eq!(restored["active"], json!([]));
    assert_eq!(restored["revision"], live.base);
    live.finish(0);
    assert_eq!(fs::read_to_string(root.join("src/core.spx")).unwrap(), core);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn patch_utf8_coordinates_distinguish_insertions_and_invalid_boundaries() {
    let root = overlay_project();
    let mut live = Session::open(&root, true);
    let core = fs::read_to_string(root.join("src/core.spx")).unwrap();
    let comment = "// café 🐝\n";
    let at = core.find('+').unwrap();
    let add = live.patch(json!([[0, "", comment], [at, "+", "-"]]));
    let accepted = live.send(&add);
    assert_eq!(accepted["status"], "verified", "{accepted}");
    let bee = comment.find('🐝').unwrap();
    for edit in [
        json!([[bee + 1, "", "x"]]),
        json!([[bee, "a", "x"]]),
        json!([[u64::MAX, "x", ""]]),
    ] {
        let delta = live.patch(edit);
        assert_eq!(live.send(&delta)["reason"], "invalid_range");
    }
    let revoke = live.patch(json!([[0, comment, ""], [at + comment.len(), "-", "+"]]));
    let restored = live.send(&revoke);
    assert_eq!(restored["revision"], live.base, "{restored}");
    live.finish(1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn patch_refusals_do_not_replace_the_last_accepted_cache() {
    let root = overlay_project();
    let core = fs::read_to_string(root.join("src/core.spx")).unwrap();
    let pos = core.find('+').unwrap();
    let mut live = Session::open(&root, true);
    let delta = live.patch(json!([[pos, "+", "-"]]));
    let accepted = live.send(&delta);
    assert_eq!(accepted["status"], "verified");
    assert_eq!(live.send(&delta)["reason"], "stale_revision");
    let mut duplicate = live.patch(json!([[pos, "-", "+"]]));
    duplicate["close"] = json!(["src/core.spx"]);
    assert_eq!(live.send(&duplicate)["reason"], "ambiguous_edit");
    let mut old = live.request(json!([]), json!([]));
    old["patches"] = json!([]);
    assert_eq!(live.send(&old)["reason"], "invalid_request");
    for (edits, reason) in [
        (json!([[pos, "+", "*"]]), "preimage_mismatch"),
        (json!([[pos, "-", "+"], [0, "", ""]]), "ambiguous_range"),
        (json!([[0, "", "a"], [0, "", "b"]]), "ambiguous_range"),
        (
            json!([[0, "module", "module"], [3, "u", "u"]]),
            "ambiguous_range",
        ),
        (json!([]), "empty_patch"),
        (json!([[0, "module"]]), "invalid_request"),
        (json!(vec![json!([0, "", "a"]); 65]), "too_many_edits"),
    ] {
        let request = live.patch(edits);
        let out = live.send(&request);
        assert_eq!(out["reason"], reason, "{out}");
    }
    let id = core.find("calculator.add").unwrap();
    let broken = live.patch(json!([[id, "calculator.add", "calculator.sum"]]));
    let rejected = live.send(&broken);
    assert_eq!(rejected["cold"]["matched"], true);
    assert_eq!(rejected["status"], "rejected");
    let replay = live.apply(json!([]), json!([]));
    assert_eq!(replay["graph"], accepted["graph"]);
    assert_eq!(replay["work"]["modules_parsed"], 0);
    assert_eq!(replay["work"]["checked_HIR_reused"], 3);
    live.finish(1);
    fs::remove_dir_all(root).unwrap();
}

fn evidence(reply: &Value) -> Value {
    json!({"schema":"semaprax.project-overlay-evidence.v1","frame":reply["frame"],"digest":reply["digest"]})
}

#[test]
fn patch_brief_evidence_is_byte_exact_bounded_and_recoverable() {
    use semaprax::audit_capsule::sha256_digest;
    let root = overlay_project();
    let core = fs::read_to_string(root.join("src/core.spx")).unwrap();
    let pos = core.find('+').unwrap();
    let mut full = Session::open(&root, true);
    let delta = full.patch(json!([[pos, "+", "-"]]));
    let first = full.raw(&delta);
    full.finish(0);
    let mut live = Session::open_mode(&root, true, true);
    let summary = live.raw(&delta);
    let reply: Value = serde_json::from_str(&summary).unwrap();
    assert_eq!(reply["schema"], "semaprax.project-overlay-brief.v1");
    assert_eq!(reply["digest"], sha256_digest(first.as_bytes()));
    assert_eq!(reply["cold"], true);
    assert_eq!(reply["work"]["modules_parsed"], 1);
    assert!(summary.len() < first.len());
    let fetch = evidence(&reply);
    let mut wrong = fetch.clone();
    wrong["digest"] = json!(sha256_digest(first.trim_end().as_bytes()));
    assert!(live.raw(&wrong).contains("evidence_mismatch"));
    assert_eq!(live.raw(&fetch), first);
    live.current = reply["revision"].clone();
    let replay = live.request(json!([]), json!([]));
    let second: Value = serde_json::from_str(&live.raw(&replay)).unwrap();
    assert_eq!(second["frame"], 2);
    assert_eq!(second["work"]["checked_HIR_reused"], 3);
    assert!(live.raw(&fetch).contains("evidence_mismatch"));
    let id = core.find("calculator.add").unwrap();
    let bad = live.patch(json!([[id, "calculator.add", "calculator.sum"]]));
    let refusal: Value = serde_json::from_str(&live.raw(&bad)).unwrap();
    assert_eq!(refusal["status"], "rejected");
    assert_eq!(refusal["revision"], reply["revision"]);
    assert_eq!(refusal["diagnostics"][0]["code"], "SPX-G172");
    let detail = live.raw(&evidence(&refusal));
    assert_eq!(refusal["digest"], sha256_digest(detail.as_bytes()));
    live.finish(1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn patch_evidence_cannot_outlive_its_authenticated_project() {
    let root = overlay_project();
    let mut live = Session::open_mode(&root, false, true);
    let req = live.request(json!([]), json!([]));
    let row: Value = serde_json::from_str(&live.raw(&req)).unwrap();
    let file = root.join("src/core.spx");
    let changed = fs::read_to_string(&file)
        .unwrap()
        .replace("left + right", "left - right");
    fs::write(file, changed).unwrap();
    let response: Value = serde_json::from_str(&live.raw(&evidence(&row))).unwrap();
    assert_eq!(response["reason"], "authentication_failed");
    assert!(response.get("revision").is_none());
    live.finish(1);
    fs::remove_dir_all(root).unwrap();
}
