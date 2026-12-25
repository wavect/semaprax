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
    let invalid = app.replace("add(multiply", "$(multiply");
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
    assert_eq!(first["start"], invalid.find('$').unwrap());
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

fn wide(root: &Path, request: Option<&Value>, revision: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    cmd.current_dir(root)
        .args(["check", "semaprax.toml", "--editor-project", "--wide"]);
    if request.is_some() {
        cmd.arg("--overlay");
    }
    if let Some(rev) = revision {
        cmd.args(["--if-revision", rev]);
    }
    let mut child = cmd
        .arg("--json")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    if let Some(req) = request {
        stdin.write_all(req.to_string().as_bytes()).unwrap();
    }
    drop(stdin);
    child.wait_with_output().unwrap()
}

fn wide_doc(output: Output, code: i32) -> Value {
    assert_eq!(
        output.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert!(output.stdout.ends_with(b"\n") && output.stdout.len() <= 8 << 20);
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["schema"], "semaprax.editor-project.v2");
    assert_eq!(doc.as_object().unwrap().len(), 8);
    for row in doc["sources"].as_array().unwrap() {
        assert_eq!(
            row["sha256"],
            sha256_digest(row["source"].as_str().unwrap().as_bytes())
        );
    }
    doc
}

fn wide_request(base: &Value, rows: Value) -> Value {
    json!({"schema":"semaprax.project-overlay.v2","base_revision":base["base_revision"],"overlays":rows})
}

#[test]
fn wide_matches_v1_inventory_and_reuses_authenticated_identical_inputs() {
    let root = overlay_project();
    let mut before = disk(&root);
    let wide_base = wide_doc(wide(&root, None, None), 0);
    before["schema"] = json!("semaprax.editor-project.v2");
    assert_eq!(wide_base, before);
    let rev = before["base_revision"].as_str();
    let app = &before["sources"][0]["source"];
    let req = wide_request(&before, json!([{"path":"src/app.spx","source":app}]));
    assert_eq!(wide_doc(wide(&root, Some(&req), None), 0), before);
    let hit = wide_doc(wide(&root, None, rev), 0);
    assert_eq!(hit["status"], "unchanged");
    assert_eq!(hit, wide_doc(wide(&root, Some(&req), rev), 0));
    refused(overlay(&root, &req), 2);
    let mut wrong = req.clone();
    wrong["schema"] = json!("semaprax.project-overlay.v1");
    refused(wide(&root, Some(&wrong), None), 2);
    refused(
        cli(
            &root,
            &[
                "semaprax.toml",
                "--editor-project",
                "--overlay",
                "--if-revision",
                rev.unwrap(),
                "--json",
            ],
        ),
        2,
    );
    refused(
        cli(
            &root,
            &[
                "semaprax.toml",
                "--editor-project",
                "--wide",
                "--wide",
                "--json",
            ],
        ),
        2,
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn wide_candidate_hit_is_checked_again_and_stale_or_rejected_work_cannot_hit() {
    let root = overlay_project();
    let base = wide_doc(wide(&root, None, None), 0);
    let app = base["sources"][0]["source"].as_str().unwrap();
    let changed = overlay_source(
        &app.replace("as add;", "as plus;")
            .replace("add(multiply", "plus(multiply"),
    );
    let mut req = wide_request(&base, json!([{"path":"src/app.spx","source":changed}]));
    let full = wide_doc(wide(&root, Some(&req), base["base_revision"].as_str()), 0);
    let rev = full["project_revision"].as_str();
    assert_ne!(full["project_revision"], base["project_revision"]);
    assert_eq!(full["status"], "verified");
    let hit = wide_doc(wide(&root, Some(&req), rev), 0);
    assert_eq!(hit["status"], "unchanged");
    for key in ["project_revision", "base_revision", "graph_digest"] {
        assert_eq!(hit[key], full[key]);
    }
    assert!(hit["projection"].is_null());
    assert_eq!(hit["sources"], json!([]));
    let mut stale = req.clone();
    stale["base_revision"] = full["project_revision"].clone();
    refused(wide(&root, Some(&stale), rev), 1);
    req["overlays"][0]["source"] = json!(app.replace("add(multiply", "?(multiply"));
    let bad = wide_doc(wide(&root, Some(&req), rev), 1);
    assert_eq!(bad["status"], "rejected");
    assert_eq!(bad["diagnostics"][0]["doc"], 0);
    assert_eq!(bad["sources"][0]["source"], req["overlays"][0]["source"]);
    for key in ["projection", "project_revision", "graph_digest"] {
        assert!(bad[key].is_null());
    }
    assert_eq!(wide_doc(wide(&root, None, None), 0), base);
    fs::remove_dir_all(root).unwrap();
}

// Thirteen closed providers beside the three calculator modules reach the
// manifest limit. Comments exercise exact source bytes without growing the
// executable entry closure or synthesizing a large nested expression.
#[test]
fn wide_sixteen_sources_cross_wire_and_source_limits_without_partial_indexes() {
    let root = overlay_project();
    let manifest = root.join("semaprax.toml");
    let mut entries = String::new();
    let mut rows = Vec::new();
    for i in 0..13 {
        let path = format!("src/extra{i:02}.spx");
        let text=format!("module calculator.extra{i:02};\n// {}\n@id(\"extra{i:02}.probe\") fn probe(value: i64) -> i64 {{ value }}\n","x".repeat(82 << 10));
        let (_, source) = semaprax::parse_canonical(&text, &path).unwrap();
        assert!(source.len() > 82 << 10 && source.len() <= 256 << 10);
        fs::write(root.join(&path), &source).unwrap();
        entries.push_str(&format!("\"{path}\", "));
        rows.push(json!({"path":path,"source":source}));
    }
    let raw = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        raw.replace(
            "\"src/tests.spx\"]",
            &format!("{entries}\"src/tests.spx\"]"),
        ),
    )
    .unwrap();
    refused(
        cli(&root, &["semaprax.toml", "--editor-project", "--json"]),
        1,
    );
    let output = wide(&root, None, None);
    let bytes = output.stdout.len();
    let full = wide_doc(output, 0);
    assert!(bytes > 1 << 20);
    assert_eq!(full["sources"].as_array().unwrap().len(), 16);
    for (i, row) in rows.iter().enumerate() {
        let doc = i + 2;
        assert_eq!(full["sources"][doc]["source"], row["source"]);
        assert!(full["projection"]["functions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["doc"] == doc && r["id"] == format!("extra{i:02}.probe")));
    }
    let revision = full["project_revision"].as_str();
    let mut req = wide_request(&full, Value::Array(rows));
    assert!(req.to_string().len() > 1 << 20);
    let hit = wide(&root, Some(&req), revision);
    assert!(hit.stdout.len() < 512 && hit.stdout.len() * 1000 < bytes);
    eprintln!(
        "editor wide 16-source snapshot {bytes} bytes, unchanged {} bytes",
        hit.stdout.len()
    );
    assert_eq!(wide_doc(hit, 0)["status"], "unchanged");
    for row in req["overlays"].as_array_mut().unwrap() {
        row["source"] = json!("x".repeat(165 << 10));
    }
    refused(wide(&root, Some(&req), revision), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn wide_preflight_uses_exact_paths_and_file_bounds_even_on_hits() {
    let root = overlay_project();
    let base = wide_doc(wide(&root, None, None), 0);
    let rev = base["base_revision"].as_str();
    let mut req = wide_request(
        &base,
        json!([{"path":"src/app.spx","source":"x".repeat((256<<10)+1)}]),
    );
    refused(wide(&root, Some(&req), rev), 1);
    req["overlays"] = json!([{"path":"../other.spx","source":base["sources"][0]["source"]}]);
    refused(wide(&root, Some(&req), rev), 1);
    req["overlays"] =
        json!([{"path":"src/app.spx","source":"one"},{"path":"src/app.spx","source":"two"}]);
    refused(wide(&root, Some(&req), rev), 2);
    req["overlays"] = json!([["src/app.spx", "two"]]);
    refused(wide(&root, Some(&req), rev), 2);
    req["surprise"] = json!(true);
    refused(wide(&root, Some(&req), rev), 2);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn contracts_are_opt_in_and_track_exact_clause_ranges_on_both_transports() {
    let root = overlay_project();
    let path = root.join("src/core.spx");
    let core = fs::read_to_string(&path).unwrap().replace(
        "requires right != 0",
        "requires right != 0\n    requires left != 7\n    ensures result == left / right",
    );
    fs::write(&path, &core).unwrap();
    let plain = report(
        cli(&root, &["semaprax.toml", "--editor-project", "--json"]),
        0,
    );
    assert!(plain["projection"].get("contracts").is_none());
    for wide in [false, true] {
        let run = |session: bool, extra: &[&str], data: &str| {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_semaprax"));
            cmd.current_dir(&root).args([
                "check",
                "semaprax.toml",
                "--editor-project",
                "--contracts",
            ]);
            if session {
                cmd.arg("--session");
            }
            if wide {
                cmd.arg("--wide");
            }
            let mut child = cmd
                .args(extra)
                .arg("--json")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(data.as_bytes())
                .unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
            out.stdout
        };
        let raw = run(false, &[], "");
        assert_eq!(raw, run(true, &[], "{\"op\":\"base\"}\n"));
        let doc: Value = serde_json::from_slice(&raw).unwrap();
        let projection = &doc["projection"];
        let headers = projection["contracts"].as_array().unwrap();
        assert_eq!(
            headers.len(),
            projection["functions"].as_array().unwrap().len()
        );
        for (i, h) in headers.iter().enumerate() {
            let f = &projection["functions"][i];
            assert_eq!(h["doc"], f["doc"]);
            assert_eq!(h["id"], f["id"]);
            let text = doc["sources"][h["doc"].as_u64().unwrap() as usize]["source"]
                .as_str()
                .unwrap();
            assert_eq!(
                text.as_bytes()[h["header_end"].as_u64().unwrap() as usize],
                b'{'
            );
        }
        let row = headers
            .iter()
            .find(|h| h["id"] == "calculator.divide")
            .unwrap();
        let expression =
            |v: &Value| &core[v[0].as_u64().unwrap() as usize..v[1].as_u64().unwrap() as usize];
        assert_eq!(expression(&row["requires"][0]), "right != 0");
        assert_eq!(expression(&row["requires"][1]), "left != 7");
        assert_eq!(expression(&row["ensures"][0]), "result == left / right");
        let replacement = core.replace("left != 7", "left != 700");
        let input = json!({"schema":if wide {"semaprax.project-overlay.v2"}else{"semaprax.project-overlay.v1"},
            "base_revision":doc["base_revision"],"overlays":[{"path":"src/core.spx","source":replacement}]});
        let line = format!("{input}\n");
        let edited = run(false, &["--overlay"], &line);
        assert_eq!(edited, run(true, &[], &line));
        let next: Value = serde_json::from_slice(&edited).unwrap();
        assert_ne!(next["projection"]["contracts"], projection["contracts"]);
        assert_eq!(fs::read_to_string(&path).unwrap(), core);
    }
    refused(
        cli(
            &root,
            &[
                "semaprax.toml",
                "--editor-project",
                "--contracts",
                "--contracts",
                "--json",
            ],
        ),
        2,
    );
    fs::remove_dir_all(root).unwrap();
}

/// A law source is shown and its subjects are rows, but no request replaces it.
#[test]
fn laws_are_part_of_the_snapshot_and_cannot_be_replaced() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/native-law-project");
    let base = disk(&root);
    let paths = base["sources"].as_array().unwrap().iter();
    let paths: Vec<_> = paths.map(|row| row["path"].as_str().unwrap()).collect();
    assert_eq!(
        paths,
        [
            "src/LAWS.spx",
            "src/app.spx",
            "src/core.spx",
            "src/tests.spx"
        ]
    );
    let projection = &base["projection"];
    assert_eq!(projection["records"], json!([]));
    let subject = &projection["identities"][0];
    assert_eq!(subject["kind"], "law_subject");
    assert_eq!(subject["target"], "native-law.add");
    assert_eq!(subject["doc"], 0);
    let request = |slot: usize, from: &str, to: &str| {
        let source = base["sources"][slot]["source"].as_str().unwrap();
        assert!(source.contains(from));
        json!({"schema":"semaprax.project-overlay.v1","base_revision":base["base_revision"],
            "overlays":[{"path":paths[slot],"source":source.replace(from, to)}]})
    };
    let edited = report(overlay(&root, &request(1, "add(1, 2)", "add(2, 2)")), 0);
    assert_eq!(edited["status"], "verified");
    refused(overlay(&root, &request(0, "right >= 0", "right >= 1")), 1);
    let plain = disk(&overlay_project());
    assert!(plain["projection"].get("records").is_none());
}
