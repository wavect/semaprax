//! `semaprax fmt --readable`: the CLI half of the contract owned by
//! `docs/CANONICAL-COMMENTS-V1.md`. The layout rules are pinned by the unit
//! cases in `src/cli/fmt/readable.rs`.

use crate::temp_dir::TempDir;
use std::process::Command;

const MANIFEST: &str = "schema = \"semaprax.project.v1\"\nname = \"notes\"\nentry = \"notes.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\nweb_exports = [\"notes.add\"]\ntests = [\"notes.tests\"]\n";
const APP: &str = "module notes.app;\nuse function @id(\"notes.add\") from notes.core as add;\n\n@id(\"notes.app.main\")\nfn main() -> i64\n{\n    // Ответ λ\n    if add(1000000000, 2000000000) == 3000000000 && add(40, 2) == 42 && add(19, 23) == 42 { add(40, 2) } else { 1 }\n    // the answer\n}\n";
const APP_READABLE: &str = "module notes.app;\nuse function @id(\"notes.add\") from notes.core as add;\n\n@id(\"notes.app.main\")\nfn main() -> i64\n{\n    // Ответ λ\n    if add(1000000000, 2000000000) == 3000000000 && add(40, 2) == 42 && add(19, 23) == 42 {\n        add(40, 2)\n    } else {\n        1\n    }\n    // the answer\n}\n";
const CORE: &str = "module notes.core;\n\n// Adds two numbers.\n@id(\"notes.add\")\nfn add(left: i64, right: i64) -> i64\n{\n    left + right\n}\n";
const TESTS: &str = "module notes.tests;\nuse function @id(\"notes.add\") from notes.core as add;\n\n@id(\"notes.tests.main\")\nfn main() -> i64\n{\n    if add(19, 23) == 42 { 0 } else { 1 }\n}\n";

fn project(label: &str) -> TempDir {
    let root = TempDir::new(&format!("fmt-readable-{label}"));
    std::fs::create_dir(root.join("src")).unwrap();
    for (name, text) in [
        ("semaprax.toml", MANIFEST),
        ("src/app.spx", APP),
        ("src/core.spx", CORE),
        ("src/tests.spx", TESTS),
    ] {
        std::fs::write(root.join(name), text).unwrap();
    }
    root
}

fn cli(arguments: &[&str]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(arguments)
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

fn success(arguments: &[&str]) -> String {
    let (status, stdout, stderr) = cli(arguments);
    assert_eq!(status, 0, "{arguments:?}: {stderr}");
    stdout
}

#[test]
fn a_project_is_printed_written_checked_and_restored() {
    let root = project("cycle");
    let dir = root.to_str().unwrap();
    let app = root.join("src/app.spx");
    success(&["fmt", dir, "--check"]);

    // Printing reads only, whatever the layout of the files is.
    let print = ["fmt", "--readable", dir, "--print"];
    let text = success(&print);
    assert_eq!(
        text,
        format!(
            "// ==== src/app.spx ====\n{APP_READABLE}// ==== src/core.spx ====\n{CORE}// ==== src/tests.spx ====\n{TESTS}"
        )
    );
    let json = success(&["fmt", "--readable", dir, "--print", "--json"]);
    let document: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(document["schema"], "semaprax.fmt-readable.v1");
    assert_eq!(document["target_width"], 100);
    assert_eq!(document["checked"], 3);
    let first = &document["sources"][0];
    assert_eq!(first["path"], "src/app.spx");
    assert_eq!(first["text"], APP_READABLE);
    assert_eq!(first["source_sha256"], first["canonical_sha256"]);
    assert_ne!(first["source_sha256"], first["readable_sha256"]);
    assert_eq!(first["over_target"], 0);
    assert!(!json.contains(dir));
    assert_eq!(std::fs::read_to_string(&app).unwrap(), APP);

    let check = ["fmt", "--readable", dir, "--check"];
    let (status, stdout, stderr) = cli(&check);
    assert_eq!(status, 1);
    assert!(stdout.is_empty());
    assert_eq!(
        stderr,
        format!("{}:8 is not in the readable layout\n", app.display())
    );
    assert_eq!(std::fs::read_to_string(&app).unwrap(), APP);

    assert!(success(&["fmt", "--readable", dir]).is_empty());
    assert_eq!(std::fs::read_to_string(&app).unwrap(), APP_READABLE);
    success(&check);
    assert_eq!(success(&print), text);
    success(&["fmt", "--readable", dir]);
    assert_eq!(std::fs::read_to_string(&app).unwrap(), APP_READABLE);

    // A Project admits its canonical text only, and `fmt` prints it again.
    let (status, _, stderr) = cli(&["check", dir]);
    assert_eq!(status, 1);
    assert!(stderr.contains("SPX-G170"), "{stderr}");
    success(&["fmt", dir]);
    assert_eq!(std::fs::read_to_string(&app).unwrap(), APP);
    assert_eq!(success(&["run", dir]), "42\n");

    // No file is written or printed when one of them does not parse.
    std::fs::write(root.join("src/tests.spx"), "module notes.tests;\n\nfn {\n").unwrap();
    for arguments in [&print[..], &["fmt", "--readable", dir]] {
        let (status, stdout, _) = cli(arguments);
        assert_eq!(status, 1);
        assert!(stdout.is_empty());
    }
    assert_eq!(std::fs::read_to_string(&app).unwrap(), APP);
    root.close().unwrap();
}

#[test]
fn a_file_keeps_its_graph_and_an_edit_returns_to_canonical() {
    let root = TempDir::new("fmt-readable-file");
    let file = root.join("wide.spx");
    let path = file.to_str().unwrap();
    let source = "module app.wide;\n\n@id(\"wide.add\")\nfn add(left: i64, right: i64) -> i64\n    requires left >= 0\n{\n    left + right\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    if add(1000000000, 2000000000) == 3000000000 && add(40, 2) == 42 && (add(1, 2) == 3 || add(3, 4) == 8) { 42 } else { 1 }\n}\n";
    std::fs::write(&file, source).unwrap();
    success(&["fmt", path]);
    let canonical = std::fs::read_to_string(&file).unwrap();
    let graph = success(&["graph", path]);

    let printed = success(&["fmt", "--readable", path, "--print"]);
    success(&["fmt", "--readable", path]);
    let readable = std::fs::read_to_string(&file).unwrap();
    assert_eq!(readable, printed);
    assert_ne!(readable, source);
    assert!(readable.lines().all(|line| line.chars().count() <= 100));
    assert_eq!(graph, success(&["graph", path]));
    assert_eq!(success(&["run", path]), "42\n");

    // An edit of the readable text is the same edit of the canonical one.
    let branch = "\n        42\n";
    assert_eq!(readable.matches(branch).count(), 1, "{readable}");
    std::fs::write(&file, readable.replace(branch, "\n        43\n")).unwrap();
    success(&["fmt", "--readable", path, "--check"]);
    success(&["fmt", path]);
    let edited = std::fs::read_to_string(&file).unwrap();
    assert_ne!(edited, canonical);
    assert_eq!(success(&["run", path]), "43\n");

    for misuse in [
        &["fmt", "--readable"][..],
        &["fmt", "--readable", path, "--json"],
        &["fmt", "--readable", path, "--check", "--print"],
        &["fmt", "--readable", "--compact", path],
        &["fmt", path, "--print"],
    ] {
        assert_eq!(cli(misuse).0, 2, "{misuse:?}");
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), edited);
    root.close().unwrap();
}
