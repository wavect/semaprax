//! Standalone explorer CLI output remains source-free and never clobbers a destination.

#[path = "explore_cli/json_codec_suitability.rs"]
mod json_codec_suitability;

use crate::cli_fixture::replace_exactly_once;
use crate::image_project::ProjectFixture;
use semaprax::project::{with_authenticated_project, ProjectCandidate, SemanticChange};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::process::Output;

impl ProjectFixture {
    fn timed_cli(&self, arguments: &[&str]) -> Output {
        crate::standalone_cli::command(self.path(), arguments)
            .env("SEMAPRAX_EXPLORER_TIMING", "1")
            .output()
            .unwrap()
    }
}

fn assert_no_temp_artifacts(fixture: &ProjectFixture) {
    assert_eq!(
        std::fs::read_dir(fixture.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with(".semaprax-explore-"))
            .count(),
        0,
        "failed publication must remove its temporary artifact"
    );
}

fn project_source_bytes(fixture: &ProjectFixture) -> Vec<(String, Vec<u8>)> {
    ["src/app.spx", "src/core.spx", "src/tests.spx"]
        .into_iter()
        .map(|path| {
            (
                path.to_owned(),
                std::fs::read(fixture.path().join(path)).unwrap(),
            )
        })
        .collect()
}

fn recovery_capsule(fixture: &ProjectFixture, intent: Value) -> (String, String) {
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        let base = snapshot.retain_revision();
        let candidate = ProjectCandidate::open(base, snapshot.project_revision())?;
        let change = SemanticChange::new(candidate.revision().project_revision(), &intent)?;
        let candidate = candidate.apply(candidate.candidate_digest(), &change)?;
        Ok((
            candidate.candidate_digest().to_owned(),
            candidate.recovery_capsule()?,
        ))
    })
    .unwrap()
}

fn deleted_declaration_capsule(fixture: &ProjectFixture) -> (String, String) {
    let source = fixture.path().join("src/core.spx");
    let text = std::fs::read_to_string(&source).unwrap();
    let text = text
        .replace("    left + right\n", "    explorer_unused(left) + right\n")
        .replace(
            "@id(\"calculator.add\")",
            "@id(\"calculator.explorer-unused\")\nfn explorer_unused(value: i64) -> i64\n{\n    value\n}\n\n@id(\"calculator.add\")",
        );
    std::fs::write(&source, text).unwrap();
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        let base = snapshot.retain_revision();
        let candidate = ProjectCandidate::open(base, snapshot.project_revision())?;
        let sever_call = SemanticChange::new(
            candidate.revision().project_revision(),
            &json!({"kind":"replace_function_body","target":"calculator.add","body":{"kind":"place","name":"left"}}),
        )?;
        let candidate = candidate.apply(candidate.candidate_digest(), &sever_call)?;
        let remove = SemanticChange::new(
            candidate.revision().project_revision(),
            &json!({"kind":"delete_declaration","target":"calculator.explorer-unused"}),
        )?;
        let candidate = candidate.apply(candidate.candidate_digest(), &remove)?;
        Ok((
            candidate.candidate_digest().to_owned(),
            candidate.recovery_capsule()?,
        ))
    })
    .unwrap()
}

fn digest(snapshot: &serde_json::Value) -> String {
    let mut canonical = snapshot.clone();
    canonical["snapshot_digest"] = serde_json::Value::Null;
    canonical.as_object_mut().unwrap().remove("snapshot_digest");
    canonical.sort_all_objects();
    let mut hash = Sha256::new();
    hash.update(b"semaprax.explorer-snapshot.v1\0");
    hash.update(canonical.to_string().as_bytes());
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(hash.finalize())
    )
}

fn timing_fields(output: &Output) -> std::collections::BTreeMap<String, String> {
    let stderr = std::str::from_utf8(&output.stderr).unwrap();
    let mut lines = stderr
        .lines()
        .filter_map(|line| line.strip_prefix("semaprax-explorer-timing-v1 "));
    let line = lines.next().expect("one opt-in timing line");
    assert!(lines.next().is_none(), "duplicate timing line");
    line.split_whitespace()
        .map(|field| field.split_once('=').expect("timing key=value"))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

#[test]
fn explorer_timing_is_opt_in_and_records_cold_warm_and_refusal_runs() {
    let fixture = ProjectFixture::calculator_named("explore-cli");
    for output in ["cold.json", "warm.json"] {
        let result = fixture.timed_cli(&[
            "explore",
            "semaprax.toml",
            "--format",
            "json",
            "--output",
            output,
        ]);
        assert!(result.status.success(), "{result:?}");
        assert!(result.stdout.is_empty());
        let fields = timing_fields(&result);
        assert_eq!(fields.get("outcome").map(String::as_str), Some("complete"));
        for field in [
            "source_load_ns",
            "projection_index_ns",
            "report_render_ns",
            "json_parse_ns",
            "total_ns",
        ] {
            assert!(fields[field].parse::<u128>().is_ok(), "{field}");
        }
        assert!(fields["transport_bytes"].parse::<usize>().unwrap() > 0);
    }
    std::fs::write(fixture.path().join("refused.json"), "sentinel\n").unwrap();
    let refused = fixture.timed_cli(&[
        "explore",
        "semaprax.toml",
        "--format",
        "json",
        "--output",
        "refused.json",
    ]);
    assert!(!refused.status.success());
    assert_eq!(
        timing_fields(&refused).get("outcome").map(String::as_str),
        Some("refused_or_incomplete")
    );
}

#[test]
fn explorer_json_is_canonical_source_free_and_carries_its_payload_digest() {
    let fixture = ProjectFixture::calculator_named("explore-cli");
    let secret = "987654321";
    let core = fixture.path().join("src/core.spx");
    let source = std::fs::read_to_string(&core).unwrap();
    let source = replace_exactly_once(&source, "left + right", &format!("left + {secret}"));
    std::fs::write(&core, source).unwrap();

    let output = fixture.cli(&[
        "explore",
        "semaprax.toml",
        "--format",
        "json",
        "--output",
        "overview.json",
    ]);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let bytes = std::fs::read(fixture.path().join("overview.json")).unwrap();
    let snapshot: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(snapshot["schema"], "semaprax.explorer-snapshot.v1");
    assert_eq!(snapshot["source_included"], false);
    assert!(snapshot.get("source_files").is_none());
    assert!(snapshot.get("source_review").is_none());
    assert_eq!(snapshot["evidence"]["entries"], json!([]));
    assert_eq!(snapshot["focus_sides"], serde_json::json!([]));
    assert_eq!(snapshot["snapshot_digest"], digest(&snapshot));
    assert!(!bytes
        .windows(secret.len())
        .any(|window| window == secret.as_bytes()));
    assert!(!bytes
        .windows(b"fn add".len())
        .any(|window| window == b"fn add"));
}

#[test]
fn explorer_rejects_invalid_flags_and_preserves_existing_destination() {
    let fixture = ProjectFixture::calculator_named("explore-cli");
    for arguments in [
        vec![
            "explore",
            "semaprax.toml",
            "--format",
            "json",
            "--format",
            "html",
            "--output",
            "duplicate.json",
        ],
        vec![
            "explore",
            "semaprax.toml",
            "--format",
            "json",
            "--output",
            "missing-capsule.json",
            "--candidate-capsule",
            "candidate.json",
        ],
        vec![
            "explore",
            "semaprax.toml",
            "--format",
            "json",
            "--output",
            "unknown.json",
            "--unknown",
        ],
    ] {
        let output = fixture.cli(&arguments);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
    }

    let destination = fixture.path().join("existing.json");
    std::fs::write(&destination, b"foreign sentinel").unwrap();
    let output = fixture.cli(&[
        "explore",
        "semaprax.toml",
        "--format",
        "json",
        "--output",
        "existing.json",
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(std::fs::read(&destination).unwrap(), b"foreign sentinel");
    assert_eq!(
        std::fs::read_dir(fixture.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with(".semaprax-explore-"))
            .count(),
        0,
        "failed publication must remove its temporary artifact"
    );
}

#[test]
fn include_source_is_explicit_bounded_and_visible_in_json_and_html() {
    let fixture = ProjectFixture::calculator_named("explore-cli");
    let secret = "918273645";
    let core = fixture.path().join("src/core.spx");
    let original = std::fs::read_to_string(&core).unwrap();
    let source = format!(
        "{}\n// </pre><script>window.__injected=1</script>\n",
        replace_exactly_once(&original, "left + right", &format!("left + {secret}"))
    );
    let source = semaprax::parse_canonical(&source, &core).unwrap().1;
    std::fs::write(&core, &source).unwrap();
    let source_bytes_before = project_source_bytes(&fixture);

    let json = fixture.cli(&[
        "explore",
        "semaprax.toml",
        "--format",
        "json",
        "--output",
        "included.json",
        "--include-source",
    ]);
    assert!(json.status.success(), "{json:?}");
    let bytes = std::fs::read(fixture.path().join("included.json")).unwrap();
    let snapshot: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(snapshot["source_included"], true);
    assert_eq!(snapshot["snapshot_digest"], digest(&snapshot));
    let files = snapshot["source_files"].as_array().unwrap();
    assert!(files.iter().any(|file| {
        file["side"] == "current"
            && file["path"] == "src/core.spx"
            && file["text"]
                .as_str()
                .is_some_and(|text| text.contains(secret))
    }));

    let html = fixture.cli(&[
        "explore",
        "semaprax.toml",
        "--format",
        "html",
        "--output",
        "included.html",
        "--include-source",
    ]);
    assert!(html.status.success(), "{html:?}");
    let html = std::fs::read_to_string(fixture.path().join("included.html")).unwrap();
    assert!(html.contains("Source included"));
    assert!(html.contains("complete source text"));
    assert!(html.contains(secret));
    assert!(html.contains("&lt;/pre&gt;&lt;script&gt;window.__injected=1&lt;/script&gt;"));
    assert!(!html.contains("</pre><script>window.__injected=1"));
    assert_eq!(project_source_bytes(&fixture), source_bytes_before);
}

#[test]
fn include_source_is_rejected_for_non_standalone_formats() {
    let fixture = ProjectFixture::calculator_named("explore-cli");
    for format in ["markdown", "svg"] {
        let output = fixture.cli(&[
            "explore",
            "semaprax.toml",
            "--format",
            format,
            "--output",
            "source.out",
            "--include-source",
        ]);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(!fixture.path().join("source.out").exists());
    }
}

fn assert_calculator_add_source(
    files: &[Value],
    side: &str,
    path: &str,
    expected_name: Option<&str>,
) {
    let mut files = files
        .iter()
        .filter(|file| file["side"] == side && file["path"] == path);
    let file = files
        .next()
        .unwrap_or_else(|| panic!("missing {side} {path}"));
    assert!(files.next().is_none(), "duplicate {side} {path}");
    let program = semaprax::parse(file["text"].as_str().unwrap(), path).unwrap();
    let mut names = program
        .functions
        .iter()
        .filter(|function| function.stable_id == "calculator.add")
        .map(|function| function.name.as_str());
    assert_eq!(
        names.next(),
        expected_name,
        "calculator.add in {side} {path}"
    );
    assert!(
        names.next().is_none(),
        "duplicate calculator.add in {side} {path}"
    );
}

#[test]
fn replayed_candidate_capsules_export_rename_and_move_source_sides() {
    let renamed = ProjectFixture::calculator_named("explore-cli");
    let (rename_digest, rename_capsule) = recovery_capsule(
        &renamed,
        json!({"kind":"rename_declaration","target":"calculator.add","name":"plus"}),
    );
    std::fs::write(renamed.path().join("rename.capsule"), rename_capsule).unwrap();
    let output = renamed.cli(&[
        "explore",
        "semaprax.toml",
        "--candidate-capsule",
        "rename.capsule",
        "--expect-candidate",
        &rename_digest,
        "--target",
        "calculator.add",
        "--format",
        "json",
        "--output",
        "rename.json",
        "--include-source",
    ]);
    assert!(output.status.success(), "{output:?}");
    let rename: Value =
        serde_json::from_slice(&std::fs::read(renamed.path().join("rename.json")).unwrap())
            .unwrap();
    assert_eq!(rename["source_included"], true);
    assert_eq!(rename["focus_sides"], json!(["candidate", "base"]));
    assert!(rename["views"]
        .as_array()
        .unwrap()
        .iter()
        .any(|view| view["query"]["side"] == "candidate"));
    let rename_sources = rename["source_files"].as_array().unwrap();
    let source_review = &rename["source_review"];
    assert_eq!(
        source_review["schema"],
        "semaprax.project-candidate-source-review.v1"
    );
    assert_eq!(source_review["candidate_revision"], rename_digest);
    assert_eq!(source_review["source_authority"], false);
    assert!(source_review["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|file| {
            file["path"] == "src/core.spx"
                && file["source_diff"]
                    .as_str()
                    .is_some_and(|diff| diff.contains("plus"))
        }));
    assert_calculator_add_source(rename_sources, "candidate", "src/core.spx", Some("plus"));
    assert_calculator_add_source(rename_sources, "base", "src/core.spx", Some("add"));

    let moved = ProjectFixture::calculator_named("explore-cli");
    let manifest_path = moved.manifest();
    let manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .replace("\"calculator.add\", ", "")
        .replace(
            "\"src/tests.spx\"]",
            "\"src/support.spx\", \"src/tests.spx\"]",
        );
    std::fs::write(manifest_path, manifest).unwrap();
    let support =
        "module calculator.support;\n@id(\"calculator.support.anchor\") fn anchor() -> i64 { 0 }\n";
    let (_, support) = semaprax::parse_canonical(support, "src/support.spx").unwrap();
    std::fs::write(moved.path().join("src/support.spx"), support).unwrap();
    let (move_digest, move_capsule) = recovery_capsule(
        &moved,
        json!({"kind":"move_declaration","target":"calculator.add","destination":"calculator.support.anchor"}),
    );
    std::fs::write(moved.path().join("move.capsule"), move_capsule).unwrap();
    let output = moved.cli(&[
        "explore",
        "semaprax.toml",
        "--candidate-capsule",
        "move.capsule",
        "--expect-candidate",
        &move_digest,
        "--target",
        "calculator.add",
        "--format",
        "json",
        "--output",
        "move.json",
        "--include-source",
    ]);
    assert!(output.status.success(), "{output:?}");
    let moved: Value =
        serde_json::from_slice(&std::fs::read(moved.path().join("move.json")).unwrap()).unwrap();
    let move_sources = moved["source_files"].as_array().unwrap();
    assert_calculator_add_source(move_sources, "base", "src/core.spx", Some("add"));
    assert_calculator_add_source(move_sources, "base", "src/support.spx", None);
    assert_calculator_add_source(move_sources, "candidate", "src/core.spx", None);
    assert_calculator_add_source(move_sources, "candidate", "src/support.spx", Some("add"));
}

#[test]
fn candidate_explore_refuses_foreign_tampered_and_wrong_digest_capsules_before_output() {
    let origin = ProjectFixture::calculator_named("explore-cli");
    let (candidate_digest, capsule) = recovery_capsule(
        &origin,
        json!({"kind":"rename_declaration","target":"calculator.add","name":"plus"}),
    );

    let foreign = ProjectFixture::calculator_named("explore-cli");
    let foreign_core = foreign.path().join("src/core.spx");
    let source = std::fs::read_to_string(&foreign_core).unwrap();
    std::fs::write(
        &foreign_core,
        replace_exactly_once(&source, "left + right", "left + 2"),
    )
    .unwrap();
    std::fs::write(foreign.path().join("foreign.capsule"), &capsule).unwrap();
    let foreign_output = foreign.cli(&[
        "explore",
        "semaprax.toml",
        "--candidate-capsule",
        "foreign.capsule",
        "--expect-candidate",
        &candidate_digest,
        "--format",
        "json",
        "--output",
        "foreign.json",
    ]);
    assert_eq!(foreign_output.status.code(), Some(1), "{foreign_output:?}");
    assert!(!foreign.path().join("foreign.json").exists());

    let tampered = ProjectFixture::calculator_named("explore-cli");
    let corrupted = capsule.replacen("calculator.add", "calculator.bad", 1);
    std::fs::write(tampered.path().join("tampered.capsule"), corrupted).unwrap();
    let tampered_output = tampered.cli(&[
        "explore",
        "semaprax.toml",
        "--candidate-capsule",
        "tampered.capsule",
        "--expect-candidate",
        &candidate_digest,
        "--format",
        "json",
        "--output",
        "tampered.json",
    ]);
    assert_eq!(
        tampered_output.status.code(),
        Some(1),
        "{tampered_output:?}"
    );
    assert!(!tampered.path().join("tampered.json").exists());

    let wrong_digest = ProjectFixture::calculator_named("explore-cli");
    std::fs::write(wrong_digest.path().join("candidate.capsule"), capsule).unwrap();
    let wrong = format!("sha256:{}", "0".repeat(64));
    let wrong_output = wrong_digest.cli(&[
        "explore",
        "semaprax.toml",
        "--candidate-capsule",
        "candidate.capsule",
        "--expect-candidate",
        &wrong,
        "--format",
        "json",
        "--output",
        "wrong.json",
    ]);
    assert_eq!(wrong_output.status.code(), Some(1), "{wrong_output:?}");
    assert!(!wrong_digest.path().join("wrong.json").exists());
}

#[test]
fn explore_refuses_existing_manifest_source_and_capsule_destinations_without_artifacts() {
    let fixture = ProjectFixture::calculator_named("explore-cli");
    let (candidate_digest, capsule) = recovery_capsule(
        &fixture,
        json!({"kind":"rename_declaration","target":"calculator.add","name":"plus"}),
    );
    let capsule_path = fixture.path().join("candidate.capsule");
    std::fs::write(&capsule_path, capsule).unwrap();
    let paths = ["semaprax.toml", "src/core.spx", "candidate.capsule"];
    let before: Vec<_> = paths
        .iter()
        .map(|path| std::fs::read(fixture.path().join(path)).unwrap())
        .collect();
    for (index, path) in paths.iter().enumerate() {
        let output = fixture.cli(&[
            "explore",
            "semaprax.toml",
            "--candidate-capsule",
            "candidate.capsule",
            "--expect-candidate",
            &candidate_digest,
            "--format",
            "json",
            "--output",
            path,
        ]);
        assert_eq!(output.status.code(), Some(1), "{path}: {output:?}");
        assert!(output.stdout.is_empty(), "{path}: {output:?}");
        assert_eq!(
            std::fs::read(fixture.path().join(path)).unwrap(),
            before[index]
        );
        assert_no_temp_artifacts(&fixture);
    }
}

#[test]
fn source_inclusive_snapshot_over_budget_fails_before_creating_any_artifact() {
    const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;
    let fixture = ProjectFixture::calculator_named("explore-cli");
    let source_bytes_before = project_source_bytes(&fixture);
    let total_source_bytes: usize = source_bytes_before
        .iter()
        .map(|(_, bytes)| bytes.len())
        .sum();
    let padding = MAX_SNAPSHOT_BYTES - total_source_bytes - 2048;
    let core = fixture.path().join("src/core.spx");
    let original = std::fs::read_to_string(&core).unwrap();
    let padded = format!("{}\n//{}\n", original.trim_end(), "x".repeat(padding));
    let canonical = semaprax::parse_canonical(&padded, &core).unwrap().1;
    std::fs::write(&core, canonical).unwrap();
    let padded_source_bytes = project_source_bytes(&fixture);
    let padded_total: usize = padded_source_bytes
        .iter()
        .map(|(_, bytes)| bytes.len())
        .sum();
    assert!(
        padded_total <= MAX_SNAPSHOT_BYTES,
        "fixture itself must fit the source input ceiling"
    );

    let output = fixture.cli(&[
        "explore",
        "semaprax.toml",
        "--format",
        "json",
        "--output",
        "oversize.json",
        "--include-source",
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("snapshot exceeds 16MiB"),
        "{output:?}"
    );
    assert!(!fixture.path().join("oversize.json").exists());
    assert_eq!(project_source_bytes(&fixture), padded_source_bytes);
    assert_no_temp_artifacts(&fixture);
}

#[test]
fn candidate_html_json_markdown_and_svg_share_exact_scope_and_change_identity() {
    let fixture = ProjectFixture::calculator_named("explore-cli");
    let (candidate, capsule) = recovery_capsule(
        &fixture,
        json!({"kind":"rename_declaration","target":"calculator.add","name":"plus"}),
    );
    std::fs::write(fixture.path().join("candidate.capsule"), capsule).unwrap();
    for (format, output) in [
        ("json", "review.json"),
        ("html", "review.html"),
        ("markdown", "review.md"),
        ("svg", "review.svg"),
    ] {
        let result = fixture.cli(&[
            "explore",
            "semaprax.toml",
            "--candidate-capsule",
            "candidate.capsule",
            "--expect-candidate",
            &candidate,
            "--target",
            "calculator.add",
            "--format",
            format,
            "--output",
            output,
        ]);
        assert!(result.status.success(), "{format}: {result:?}");
    }
    let json: Value =
        serde_json::from_slice(&std::fs::read(fixture.path().join("review.json")).unwrap())
            .unwrap();
    let evidence = &json["evidence"];
    assert_eq!(evidence["schema"], "semaprax.explorer-evidence-index.v1");
    let entries = evidence["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    let candidate_entry = entries
        .iter()
        .find(|entry| entry["subject"]["side"] == "candidate")
        .unwrap();
    assert_eq!(candidate_entry["target"], "calculator.add");
    assert_eq!(candidate_entry["states"]["function_summary"], "available");
    assert_eq!(candidate_entry["states"]["dependency_summary"], "available");
    assert_eq!(candidate_entry["states"]["analysis_coverage"], "available");
    assert_eq!(candidate_entry["states"]["contract_delta"], "available");
    assert_eq!(candidate_entry["states"]["ownership_delta"], "available");
    assert_eq!(
        candidate_entry["subject"],
        json["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|view| view["query"]["mode"] == "context" && view["query"]["side"] == "candidate")
            .unwrap()["summary"]["subject"]
    );
    assert!(candidate_entry["compact"]["function_summary"]
        .get("span")
        .is_none());
    assert!(
        candidate_entry["compact"]["dependency_summary"]["facets"][0]
            .get("handle")
            .is_none()
    );
    assert!(candidate_entry["compact"]["contract_delta"]
        .get("source_bindings")
        .is_none());
    assert!(candidate_entry["compact"]["ownership_delta"]
        .get("functions")
        .is_none());
    assert_eq!(json["source_review"], Value::Null);
    let html = std::fs::read_to_string(fixture.path().join("review.html")).unwrap();
    assert!(
        html.find("semaprax.explorer-evidence-index.v1")
            < html.find("const semapraxExplorerHostEvidence"),
        "the offline host must capture the already-loaded evidence API"
    );
    let prefix = "<script id=snapshot type=application/json>";
    let embedded = html
        .split_once(prefix)
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let embedded: Value = serde_json::from_str(embedded).unwrap();
    assert_eq!(embedded, json);
    let identity = json["snapshot_digest"].as_str().unwrap();
    let changed = json["changes"]["catalog"]["roots"]
        .as_array()
        .unwrap()
        .len();
    let markdown = std::fs::read_to_string(fixture.path().join("review.md")).unwrap();
    let svg = std::fs::read_to_string(fixture.path().join("review.svg")).unwrap();
    assert!(markdown.contains("Evidence availability: `available`"));
    assert!(markdown.contains("candidate: function_summary=available"));
    let truncated = json["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|view| view["query"]["mode"] == "context" && view["query"]["side"] == "candidate")
        .unwrap()["summary"]["truncation"]["truncated"]
        .as_bool()
        .unwrap();
    let completeness = if truncated {
        "incomplete"
    } else {
        "complete within the retained compiler view"
    };
    assert!(markdown.contains(&format!("Scope status: {completeness}")));
    assert!(svg.contains(if truncated {
        "incomplete selected scope"
    } else {
        "complete within retained compiler view"
    }));
    assert!(markdown.contains(identity));
    assert!(svg.contains(identity));
    assert!(markdown.contains(&candidate));
    assert!(svg.contains(&candidate));
    assert!(markdown.contains(&format!("Changed declarations: {changed}")));
    assert!(svg.contains(&format!("changed declarations: {changed}")));
    assert!(markdown.contains("calculator.add"));
    assert!(svg.contains("calculator.add"));
}

#[test]
fn replayed_deletion_capsule_keeps_removed_target_reviewable_on_base_side() {
    let fixture = ProjectFixture::calculator_named("explore-cli");
    let (candidate_digest, capsule) = deleted_declaration_capsule(&fixture);
    std::fs::write(fixture.path().join("delete.capsule"), capsule).unwrap();
    let output = fixture.cli(&[
        "explore",
        "semaprax.toml",
        "--candidate-capsule",
        "delete.capsule",
        "--expect-candidate",
        &candidate_digest,
        "--target",
        "calculator.explorer-unused",
        "--format",
        "json",
        "--output",
        "deleted.json",
    ]);
    assert!(output.status.success(), "{output:?}");
    let report: Value =
        serde_json::from_slice(&std::fs::read(fixture.path().join("deleted.json")).unwrap())
            .unwrap();
    assert_eq!(report["focus_sides"], json!(["base"]));
    assert_eq!(report["source_included"], false);
    let views = report["views"].as_array().unwrap();
    assert!(views.iter().any(|view| {
        view["query"]["mode"] == "context"
            && view["query"]["side"] == "base"
            && view["query"]["target"] == "calculator.explorer-unused"
    }));
    assert!(!views.iter().any(|view| {
        view["query"]["mode"] == "context" && view["query"]["side"] == "candidate"
    }));
    assert!(views.iter().any(|view| {
        view["query"]["mode"] == "overview" && view["query"]["side"] == "candidate"
    }));
    assert_no_temp_artifacts(&fixture);
}
