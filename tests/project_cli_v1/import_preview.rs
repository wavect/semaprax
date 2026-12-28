use super::{calculator_project, cli, fixture, package_files, sha256, stderr, stdout, Fixture};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

const IMPORT: &str = "use function @id(\"calculator.divide\") from calculator.core as divide;\n";

fn broken(name: &str) -> Fixture {
    let fixture = fixture(name);
    let path = fixture.root.join("src/app.spx");
    let source = fs::read_to_string(&path).unwrap();
    assert!(source.contains(IMPORT));
    fs::write(path, source.replace(IMPORT, "")).unwrap();
    fixture
}

fn hash(bytes: &[u8]) -> String {
    format!("sha256:{}", sha256::sha256_hex(bytes))
}

fn inputs(root: &Path) -> String {
    let mut frames = b"semaprax.project-import-inputs.v1\0".to_vec();
    for path in calculator_project::PATHS {
        let bytes = fs::read(root.join(path)).unwrap();
        if path != "semaprax.toml" {
            frames.extend((path.len() as u64).to_le_bytes());
            frames.extend(path.as_bytes());
        }
        frames.extend((bytes.len() as u64).to_le_bytes());
        frames.extend(bytes);
    }
    hash(&frames)
}

fn preview(root: &Path, guard: Option<&str>, verified: bool) -> Value {
    let files = package_files(&root.join("src"));
    let manifest = fs::read(root.join("semaprax.toml")).unwrap();
    let mut args = vec!["check", "semaprax.toml", "--preview-import"];
    if let Some(expected) = guard {
        args.extend(["--if-inputs", expected]);
    }
    args.push("--json");
    let output = cli(root, &args);
    assert_eq!(
        output.status.code(),
        Some(if verified { 0 } else { 1 }),
        "{} {}",
        stdout(&output),
        stderr(&output)
    );
    assert!(output.stderr.is_empty());
    assert_eq!(package_files(&root.join("src")), files);
    assert_eq!(fs::read(root.join("semaprax.toml")).unwrap(), manifest);
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let schema = "semaprax.project-import-preview.v1";
    if verified {
        assert_eq!(report["schema"], schema);
        assert_eq!(report["status"], "verified");
        assert_eq!(report["inputs"], inputs(root));
        assert_eq!(report["manifest"], hash(&manifest));
    } else {
        assert_eq!(report, json!({"schema":schema,"status":"refused"}));
    }
    report
}

#[test]
fn project_import_preview_matches_an_independent_project_check() {
    let fixture = broken("preview-one");
    let root = &fixture.root;
    let report = preview(root, None, true);
    assert_eq!(preview(root, Some(&inputs(root)), true), report);
    let path = root.join("src/app.spx");
    let mut candidate = fs::read_to_string(&path).unwrap();
    let before = hash(candidate.as_bytes());
    let start = "module calculator.app;\n".len();
    candidate.insert_str(start, IMPORT);
    assert_eq!(
        report["edit"],
        json!({
            "path":"src/app.spx","start":start,"end":start,"replacement":IMPORT,
            "before":before,"after":hash(candidate.as_bytes())
        })
    );
    assert_eq!(
        report["provider"],
        json!({
            "module":"calculator.core","name":"divide","id":"calculator.divide","path":"src/core.spx"
        })
    );
    // Only the test writes the returned edit. The ordinary loader independently
    // authenticates the proposed bytes and derives both reported digests.
    fs::write(path, candidate).unwrap();
    semaprax::project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        assert_eq!(report["revision"], snapshot.project_revision());
        assert_eq!(report["graph"], snapshot.semantic_graph_digest());
        Ok(())
    })
    .unwrap();
    preview(root, None, false);
}

#[test]
fn project_import_preview_binds_other_sources_and_rejects_bad_guards() {
    let fixture = broken("preview-stale");
    let root = &fixture.root;
    let old = inputs(root);
    let path = root.join("src/core.spx");
    let source = fs::read_to_string(&path).unwrap();
    fs::write(path, source.replace("left / right", "left + right")).unwrap();
    assert_ne!(old, inputs(root));
    preview(root, Some(&old), false);
    preview(root, None, true);
    let usage = cli(
        root,
        &[
            "check",
            "semaprax.toml",
            "--preview-import",
            "--if-inputs",
            "sha256:bad",
            "--json",
        ],
    );
    assert_eq!(usage.status.code(), Some(2));
    assert!(usage.stdout.is_empty());
}

#[test]
fn project_import_preview_suppresses_ambiguous_conflicting_or_failing_edits() {
    let fixture = broken("preview-failures");
    let root = &fixture.root;
    let app = root.join("src/app.spx");
    let original = fs::read_to_string(&app).unwrap();
    fs::write(root.join("src/unlisted.spx"),"module extra;\n\n@id(\"extra.absent\")\nfn absent(left: i64, right: i64) -> i64\n{\n    left + right\n}\n").unwrap();
    for source in [
        original.replace("divide(4, 2)", "divide(4, true)"),
        original.replace("divide(4, 2)", "absent(4, 2)"),
        original.replace(
            "module calculator.app;\n",
            &format!(
                "module calculator.app;\n{}",
                IMPORT.replace("as divide", "as other")
            ),
        ),
        original.replace("divide(4, 2)", "divide(4,"),
    ] {
        fs::write(&app, source).unwrap();
        preview(root, None, false);
    }
    fs::write(app, original).unwrap();
    let tests = root.join("src/tests.spx");
    let source = fs::read_to_string(&tests).unwrap();
    let second = source.replace(IMPORT,"").replace("@id(\"calculator.tests.main\")",
        "@id(\"calculator.tests.divide\")\nfn divide(left: i64, right: i64) -> i64\n{\n    left + right\n}\n\n@id(\"calculator.tests.main\")");
    fs::write(&tests, second).unwrap();
    preview(root, None, false);
    fs::write(
        tests,
        source.replace(
            "@id(\"calculator.tests.main\")",
            "permit { fs.read }\n\n@id(\"calculator.tests.main\")",
        ),
    )
    .unwrap();
    preview(root, None, false);
}
