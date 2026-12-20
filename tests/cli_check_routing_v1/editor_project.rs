use super::{cli, fs, overlay_input, overlay_project, overlay_source, Command, Output, Path};
use semaprax::audit_capsule::sha256_digest;
use serde_json::{json, Value};
use std::io::Write;
use std::process::Stdio;

fn disk(root: &Path) -> Value {
    report(
        cli(root, &["semaprax.toml", "--editor-project", "--json"]),
        0,
    )
}

fn poll(root: &Path, revision: &str) -> Output {
    cli(
        root,
        &[
            "semaprax.toml",
            "--editor-project",
            "--if-revision",
            revision,
            "--json",
        ],
    )
}

fn overlay(root: &Path, request: &Value) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(root)
        .args([
            "check",
            "semaprax.toml",
            "--editor-project",
            "--overlay",
            "--json",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn report(output: Output, code: i32) -> Value {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert!(output.stdout.ends_with(b"\n") && output.stdout.len() <= 1 << 20);
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["schema"], "semaprax.editor-project.v1");
    assert_eq!(doc.as_object().unwrap().len(), 8);
    for row in doc["sources"].as_array().unwrap() {
        assert_eq!(
            row["sha256"],
            sha256_digest(row["source"].as_str().unwrap().as_bytes())
        );
    }
    doc
}

fn refused(output: Output, code: i32) {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
}

#[test]
fn disk_authenticates_only_declared_bytes_and_exact_symbol_tokens() {
    let root = overlay_project();
    fs::write(root.join("src/unlisted.spx"), "ignored").unwrap();
    let result = disk(&root);
    assert_eq!(result, disk(&root));
    assert_eq!(result["status"], "verified");
    assert_eq!(result["diagnostics"], json!([]));
    let checked = overlay_input(&root, json!([]));
    assert_eq!(result["base_revision"], checked["base_revision"]);
    assert_eq!(result["project_revision"], checked["base_revision"]);
    let sources = result["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 3);
    for (row, path) in sources
        .iter()
        .zip(["src/app.spx", "src/core.spx", "src/tests.spx"])
    {
        assert_eq!(row["path"], path);
        assert_eq!(row["source"], fs::read_to_string(root.join(path)).unwrap());
    }
    let index = &result["projection"];
    assert_eq!(index.as_object().unwrap().len(), 4);
    let identities = index["identities"].as_array().unwrap();
    assert_eq!(
        identities.len(),
        index["functions"].as_array().unwrap().len() + index["imports"].as_array().unwrap().len()
    );
    for row in identities {
        let doc = row["doc"].as_u64().unwrap() as usize;
        let start = row["start"].as_u64().unwrap() as usize;
        let end = row["end"].as_u64().unwrap() as usize;
        let source = sources[doc]["source"].as_str().unwrap();
        assert_eq!(&source[start..end], row["target"].to_string());
        let (key, field) = match row["kind"].as_str().unwrap() {
            "declaration_id" => ("functions", "id"),
            "import_id" => ("imports", "target"),
            other => panic!("unexpected identity {other}"),
        };
        assert!(index[key]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["doc"] == doc && r[field] == row["target"]));
    }
    for key in ["functions", "imports", "calls"] {
        let rows = index[key].as_array().unwrap();
        assert!(!rows.is_empty());
        let mut previous = None;
        for row in rows {
            let slot = row["doc"].as_u64().unwrap() as usize;
            let source = sources[slot]["source"].as_str().unwrap();
            let start = row["start"].as_u64().unwrap() as usize;
            let end = row["end"].as_u64().unwrap() as usize;
            assert!(previous.is_none_or(|p| p < (slot, start)));
            previous = Some((slot, start));
            let (a, b) = if key == "functions" {
                (
                    row["name_start"].as_u64().unwrap() as usize,
                    row["name_end"].as_u64().unwrap() as usize,
                )
            } else {
                (start, end)
            };
            assert!(start <= a && b <= end && end <= source.len());
            assert_eq!(row["name"], &source[a..b]);
        }
    }
    assert!(index["calls"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["doc"] == 2
            && r["caller"] == "calculator.tests.main"
            && r["target"] == "calculator.add"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn joint_overlays_rebind_caller_and_alias_without_publishing() {
    let root = overlay_project();
    let disk_before = disk(&root);
    let app = fs::read_to_string(root.join("src/app.spx")).unwrap();
    let core = fs::read_to_string(root.join("src/core.spx")).unwrap();
    let consumer = overlay_source(
        &app.replace("as add;", "as plus;")
            .replace("add(multiply", "plus(multiply"),
    );
    let provider = overlay_source(&core.replace("left + right", "left + right + 1"));
    let mut req = overlay_input(
        &root,
        json!([{"path":"src/core.spx","source":provider},
        {"path":"src/app.spx","source":consumer}]),
    );
    let after = report(overlay(&root, &req), 0);
    assert_eq!(after["status"], "verified");
    assert_eq!(after["base_revision"], disk_before["project_revision"]);
    assert_ne!(after["project_revision"], after["base_revision"]);
    assert_ne!(after["graph_digest"], disk_before["graph_digest"]);
    assert_eq!(after["sources"][0]["source"], consumer);
    assert_eq!(after["sources"][1]["source"], provider);
    assert_eq!(after["sources"][2], disk_before["sources"][2]);
    for key in ["imports", "calls"] {
        assert!(after["projection"][key]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["doc"] == 0 && r["name"] == "plus" && r["target"] == "calculator.add"));
    }
    req["overlays"].as_array_mut().unwrap().reverse();
    assert_eq!(report(overlay(&root, &req), 0), after);
    assert_eq!(disk(&root), disk_before);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rejected_overlay_spans_are_bound_to_attempted_bytes_only() {
    let root = overlay_project();
    let disk_before = disk(&root);
    let app = fs::read_to_string(root.join("src/app.spx")).unwrap();
    let invalid = app.replace("add(multiply", "?(multiply");
    let req = overlay_input(&root, json!([{"path":"src/app.spx","source":invalid}]));
    let rejection = report(overlay(&root, &req), 1);
    assert_eq!(rejection["status"], "rejected");
    assert_eq!(rejection["base_revision"], disk_before["project_revision"]);
    assert_eq!(rejection["sources"][0]["source"], invalid);
    for key in ["projection", "project_revision", "graph_digest"] {
        assert_eq!(rejection.get(key), Some(&Value::Null));
    }
    let first = &rejection["diagnostics"][0];
    assert_eq!(first["doc"], 0, "{first}");
    assert!(first["code"].as_str().unwrap().starts_with("SPX-"));
    assert_eq!(first["start"], invalid.find('?').unwrap());
    assert!(first["end"].as_u64().unwrap() as usize <= invalid.len());
    assert_eq!(disk(&root), disk_before);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn poll_reauthenticates_disk_and_refuses_stale_or_invalid_requests() {
    let root = overlay_project();
    let before = disk(&root);
    let revision = before["base_revision"].as_str().unwrap();
    let unchanged = report(poll(&root, revision), 0);
    assert_eq!(unchanged["status"], "unchanged");
    assert_eq!(unchanged["graph_digest"], before["graph_digest"]);
    assert_eq!(unchanged["project_revision"], revision);
    assert_eq!(unchanged["sources"], json!([]));
    assert!(unchanged["projection"].is_null());
    let path = root.join("src/core.spx");
    let core = fs::read_to_string(&path).unwrap();
    let request = overlay_input(&root, json!([{"path":"src/core.spx","source":core}]));
    fs::write(
        &path,
        overlay_source(&core.replace("left + right", "left + right + 1")),
    )
    .unwrap();
    let fresh = report(poll(&root, revision), 0);
    assert_eq!(fresh["status"], "verified");
    assert_ne!(fresh["base_revision"], revision);
    assert_eq!(fresh, disk(&root));
    refused(overlay(&root, &request), 1);
    refused(poll(&root, "sha256:ABC"), 2);
    fs::write(path, "invalid disk source").unwrap();
    refused(poll(&root, revision), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn editor_refuses_path_escape_duplicate_overflow_and_extra_flags() {
    let root = overlay_project();
    let before = disk(&root);
    let mut request = overlay_input(&root, json!([]));
    for path in ["../outside.spx", "src/unlisted.spx", "semaprax.toml"] {
        request["overlays"] = json!([{"path":path,"source":"ignored"}]);
        refused(overlay(&root, &request), 1);
    }
    request["overlays"] =
        json!([{"path":"src/core.spx","source":"a"},{"path":"src/core.spx","source":"b"}]);
    refused(overlay(&root, &request), 2);
    request["overlays"] = json!([{"path":"src/core.spx","source":"x".repeat(256 << 10)}]);
    refused(overlay(&root, &request), 1);
    for args in [
        &["semaprax.toml", "--editor-project", "--brief", "--json"][..],
        &[
            "semaprax.toml",
            "--editor-project",
            "--compare-cold",
            "--json",
        ],
        &[
            "semaprax.toml",
            "--editor-project",
            "--overlay",
            "--if-revision",
            "invalid",
            "--json",
        ],
        &["semaprax.toml", "--editor-project"],
        &["semaprax.toml", "--overlay", "--brief", "--json"],
        &["src/core.spx", "--editor-project", "--json"],
    ] {
        refused(cli(&root, args), 2);
    }
    assert_eq!(disk(&root), before);
    fs::remove_dir_all(root).unwrap();
}
