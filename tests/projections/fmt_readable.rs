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

/// Every file below `root` with its bytes.
fn inventory(root: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                files.push((path, bytes));
            }
        }
    }
    files.sort();
    files
}

fn refused(arguments: &[&str]) -> Vec<serde_json::Value> {
    let (status, stdout, stderr) = cli(arguments);
    assert_eq!(status, 1, "{arguments:?}: {stdout}{stderr}");
    let rows: Vec<serde_json::Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(!rows.is_empty(), "{arguments:?}: {stderr}");
    rows
}

/// The bytes that a row names in its file under `root`. Its line and column
/// must be those of its first byte.
fn named(root: &std::path::Path, row: &serde_json::Value) -> String {
    let text = std::fs::read_to_string(root.join(row["path"].as_str().unwrap())).unwrap();
    let at = |field: &str| row["location"][field].as_u64().unwrap() as usize;
    let before = &text[..at("start")];
    let line = before.rsplit('\n').next().unwrap();
    assert_eq!(at("line"), before.matches('\n').count() + 1, "{row}");
    assert_eq!(at("column"), line.chars().count() + 1, "{row}");
    text[at("start")..at("end")].split_whitespace().collect()
}

/// The readable Project at `readable` has the errors of its canonical copy at
/// `canonical`, each in its own text. Neither check writes.
fn same_errors(readable: &std::path::Path, canonical: &std::path::Path) -> Vec<serde_json::Value> {
    let before = inventory(readable);
    let found = refused(&["check", "--readable", readable.to_str().unwrap(), "--json"]);
    assert_eq!(inventory(readable), before);
    let expected = refused(&["check", canonical.to_str().unwrap(), "--json"]);
    assert_eq!(found.len(), expected.len(), "{found:?}\n{expected:?}");
    for (row, copy) in found.iter().zip(&expected) {
        for field in ["code", "severity", "message", "path", "help"] {
            assert_eq!(row[field], copy[field]);
        }
        assert_eq!(named(readable, row), named(canonical, copy));
    }
    found
}

#[test]
fn a_readable_project_is_checked_as_its_canonical_copy() {
    let root = project("check");
    let example = TempDir::new("fmt-readable-example");
    std::fs::create_dir(example.join("src")).unwrap();
    let from = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/indexed-updates");
    for name in [
        "semaprax.toml",
        "src/app.spx",
        "src/tests.spx",
        "src/updates.spx",
    ] {
        std::fs::write(example.join(name), std::fs::read(from.join(name)).unwrap()).unwrap();
    }
    for dir in [&root, &example] {
        let dir = dir.to_str().unwrap();
        let text = success(&["check", dir]);
        let json = success(&["check", dir, "--json"]);
        success(&["fmt", "--readable", dir]);
        let before = inventory(std::path::Path::new(dir));
        assert_eq!(success(&["check", "--readable", dir]), text);
        assert_eq!(success(&["check", dir, "--readable", "--json"]), json);
        assert_eq!(inventory(std::path::Path::new(dir)), before);
        // The ordinary check still admits the canonical text only.
        assert!(cli(&["check", dir]).2.contains("SPX-G170"));
    }
    let dir = root.to_str().unwrap();
    let file = root.join("src/app.spx");
    for misuse in [
        &["check", "--readable", file.to_str().unwrap()][..],
        &["check", "--readable", "--readable", dir],
        &["check", dir, "--readable", "--lint"],
    ] {
        assert_eq!(cli(misuse).0, 2, "{misuse:?}");
    }
    example.close().unwrap();
    root.close().unwrap();
}

#[test]
fn errors_of_a_readable_project_are_in_the_saved_text() {
    let (readable, canonical) = (project("places"), project("places-copy"));
    let dir = readable.to_str().unwrap();
    let app = readable.join("src/app.spx");
    let broken = APP_READABLE.replace("        1\n", "        missing\n");
    std::fs::write(&app, &broken).unwrap();
    std::fs::write(
        canonical.join("src/app.spx"),
        APP.replace("{ 1 }", "{ missing }"),
    )
    .unwrap();
    let rows = same_errors(&readable, &canonical);
    assert_eq!(rows[0]["path"], "src/app.spx");
    assert_eq!(named(&readable, &rows[0]), "missing");
    assert_eq!(rows[0]["location"]["line"], 11);
    assert_eq!(rows[0]["location"]["column"], 9);
    let (status, stdout, stderr) = cli(&["check", "--readable", dir]);
    assert_eq!((status, stdout.as_str()), (1, ""));
    assert!(stderr.contains(" at src/app.spx:11:9"), "{stderr}");

    // The next check reads the edited text, so no earlier place survives.
    let comment = "    // Ответ λ\n";
    let moved = broken.replace(comment, &format!("{comment}    // ещё\n"));
    std::fs::write(&app, moved).unwrap();
    let rows = refused(&["check", "--readable", dir, "--json"]);
    assert_eq!(named(&readable, &rows[0]), "missing");
    assert_eq!(rows[0]["location"]["line"], 12);
    std::fs::write(&app, APP_READABLE).unwrap();
    success(&["check", "--readable", dir]);

    // A signature in one module breaks the long expression of another.
    let core = CORE.replace("left: i64, right: i64", "left: i64");
    let core = core.replace("left + right", "left");
    for root in [&readable, &canonical] {
        std::fs::write(root.join("src/core.spx"), &core).unwrap();
    }
    std::fs::write(canonical.join("src/app.spx"), APP).unwrap();
    let rows = same_errors(&readable, &canonical);
    assert!(rows.iter().any(|row| row["path"] == "src/app.spx"));
    canonical.close().unwrap();
    readable.close().unwrap();
}

#[test]
fn a_readable_check_refuses_every_other_layout() {
    let root = project("drift");
    let dir = root.to_str().unwrap();
    let app = root.join("src/app.spx");
    let spaced = APP_READABLE.replace("        1\n", "         1\n");
    // The canonical text has a long line, so it is not in this layout either.
    for (text, line) in [(spaced.as_str(), 11), (APP, 8)] {
        std::fs::write(&app, text).unwrap();
        let before = inventory(&root);
        let rows = refused(&["check", "--readable", dir, "--json"]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["code"], "SPX-G170");
        assert_eq!(rows[0]["path"], "src/app.spx");
        assert_eq!(rows[0]["location"]["line"], line);
        assert_eq!(inventory(&root), before);
    }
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
