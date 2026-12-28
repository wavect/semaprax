//! `semaprax fmt` keeps `//` comments: the CLI half of the contract owned by
//! `docs/CANONICAL-COMMENTS-V1.md`. The placement rules themselves are pinned
//! by the unit cases in `src/format/comments.rs`.

use crate::temp_dir::TempDir;
use std::process::Command;

const COMMENTED: &str = "// Calculator with notes.\nmodule app.calc;\n\n// Adds two numbers.\n@id(\"calc.add\")\nfn add(left: i64, right: i64) -> i64\n    requires left >= 0 // only non-negative\n{\n    left + right // the sum\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    // start\n    let base = add(19, 23);\n    base // done\n}\n// trailing note\n";

const CANONICAL: &str = "// Calculator with notes.\nmodule app.calc;\n\n// Adds two numbers.\n// only non-negative\n@id(\"calc.add\")\nfn add(left: i64, right: i64) -> i64\n    requires left >= 0\n{\n    left + right\n    // the sum\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    // start\n    let base = add(19, 23);\n    base\n    // done\n}\n// trailing note\n";

fn fixture(label: &str) -> TempDir {
    TempDir::new(&format!("fmt-comments-{label}"))
}

fn cli(arguments: &[&str]) -> (i32, Vec<u8>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(arguments)
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        output.stdout,
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn fmt_keeps_comments_and_is_idempotent() {
    let root = fixture("keep");
    let path = root.join("calc.spx");
    std::fs::write(&path, COMMENTED).unwrap();
    let text = path.to_str().unwrap();

    let (status, _, stderr) = cli(&["fmt", text, "--check"]);
    assert_eq!(status, 1, "a file with misplaced comments is not canonical");
    assert_eq!(
        stderr,
        format!("{}:5 is not canonically formatted\n", path.display())
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), COMMENTED);

    let (status, stdout, stderr) = cli(&["fmt", text]);
    assert_eq!(status, 0, "{stderr}");
    assert!(stdout.is_empty() && stderr.is_empty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), CANONICAL);

    let (status, _, stderr) = cli(&["fmt", text, "--check"]);
    assert_eq!(status, 0, "{stderr}");
    let (status, _, _) = cli(&["fmt", text]);
    assert_eq!(status, 0);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), CANONICAL);

    let (status, stdout, _) = cli(&["run", text]);
    assert_eq!(status, 0);
    assert_eq!(stdout, b"42\n");
    root.close().unwrap();
}

#[test]
fn fmt_keeps_variant_and_resource_body_comments() {
    let source = "module app.items;\n\n@id(\"items.choice\")\nvariant Choice {\n    // before unit\n    @id(\"items.choice.a\")\n    A,\n    // after unit\n    @id(\"items.choice.b\")\n    B { // after case open\n        @id(\"items.choice.b.value\")\n        value: i64, // after field\n        // before case close\n    },\n    // after payload case\n}\n\n@id(\"items.token\")\nresource Token {\n    @id(\"items.token.drop\")\n    drop trivial; // after drop\n    // before resource close\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n";
    let root = fixture("variant-resource");
    let path = root.join("items.spx");
    std::fs::write(&path, source).unwrap();
    let text = path.to_str().unwrap();

    let (status, _, stderr) = cli(&["fmt", text]);
    assert_eq!(status, 0, "{stderr}");
    let once = std::fs::read_to_string(&path).unwrap();
    let (status, _, stderr) = cli(&["fmt", text, "--check"]);
    assert_eq!(status, 0, "{stderr}");
    let (status, _, stderr) = cli(&["fmt", text]);
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), once);
    assert_eq!(once.matches("//").count(), 8);
    root.close().unwrap();
}

#[test]
fn comments_do_not_reach_the_semantic_graph() {
    let root = fixture("graph");
    let commented = root.join("calc.spx");
    let plain = root.join("plain.spx");
    std::fs::write(&commented, CANONICAL).unwrap();
    let stripped: String = CANONICAL
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(&plain, &stripped).unwrap();
    let (status, _, stderr) = cli(&["fmt", plain.to_str().unwrap(), "--check"]);
    assert_eq!(status, 0, "the comment-free form is canonical: {stderr}");

    let (status, with_comments, _) = cli(&["graph", commented.to_str().unwrap()]);
    assert_eq!(status, 0);
    let (status, without_comments, _) = cli(&["graph", plain.to_str().unwrap()]);
    assert_eq!(status, 0);
    let normalize = |bytes: Vec<u8>| {
        String::from_utf8(bytes)
            .unwrap()
            .replace("plain.spx", "calc.spx")
    };
    assert_eq!(normalize(with_comments), normalize(without_comments));
    root.close().unwrap();
}

const PROJECT_MANIFEST: &str = "schema = \"semaprax.project.v1\"\nname = \"notes\"\nentry = \"notes.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\nweb_exports = [\"notes.add\"]\ntests = [\"notes.tests\"]\n";
const APP_DRIFTED: &str = "module notes.app;\nuse function @id(\"notes.add\") from notes.core as add;\n\n@id(\"notes.app.main\")\nfn main() -> i64\n{\n    add(40, 2) // the answer\n}\n";
const APP_CANONICAL: &str = "module notes.app;\nuse function @id(\"notes.add\") from notes.core as add;\n\n@id(\"notes.app.main\")\nfn main() -> i64\n{\n    add(40, 2)\n    // the answer\n}\n";
const CORE_CANONICAL: &str = "module notes.core;\n\n// Adds two numbers.\n@id(\"notes.add\")\nfn add(left: i64, right: i64) -> i64\n{\n    left + right\n}\n";
const TESTS_DRIFTED: &str = "// Conformance suite.\nmodule notes.tests;\nuse function @id(\"notes.add\") from notes.core as add;\n\n@id(\"notes.tests.main\")\nfn main() -> i64\n{\n        if add(19, 23) == 42 { 0 } else { 1 }\n}\n";
const TESTS_CANONICAL: &str = "// Conformance suite.\nmodule notes.tests;\nuse function @id(\"notes.add\") from notes.core as add;\n\n@id(\"notes.tests.main\")\nfn main() -> i64\n{\n    if add(19, 23) == 42 { 0 } else { 1 }\n}\n";

fn write_project(root: &std::path::Path) {
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("semaprax.toml"), PROJECT_MANIFEST).unwrap();
    std::fs::write(root.join("src/app.spx"), APP_DRIFTED).unwrap();
    std::fs::write(root.join("src/core.spx"), CORE_CANONICAL).unwrap();
    std::fs::write(root.join("src/tests.spx"), TESTS_DRIFTED).unwrap();
}

fn read(root: &std::path::Path, relative: &str) -> String {
    std::fs::read_to_string(root.join(relative)).unwrap()
}

/// A Project admits the text with the provided functions only, so `fmt <dir>`
/// writes them; the same file alone keeps the short text.
#[test]
fn fmt_of_a_project_prints_the_text_the_project_admits() {
    const SHORT: &str = "module notes.app;\n\n@id(\"notes.app.main\")\nfn main() -> i64\n{\n    let parts = string_split(str\"a,b,c\", str\",\");\n    i64_from_usize(vec_len<string>(parts))\n}\n";
    let root = fixture("project-provided");
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(root.join("semaprax.toml"), "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"notes\"\nversion = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n\n[modules]\nentry = \"notes.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"notes.tests\"]\n\n[exports]\nweb = []\n").unwrap();
    std::fs::write(root.join("src/app.spx"), SHORT).unwrap();
    std::fs::write(
        root.join("src/tests.spx"),
        "module notes.tests;\n\n@id(\"notes.tests.main\")\nfn main() -> i64\n{\n    0\n}\n",
    )
    .unwrap();
    std::fs::write(root.join("alone.spx"), SHORT).unwrap();
    let dir = root.to_str().unwrap();
    let (status, _, stderr) = cli(&["check", dir]);
    assert_eq!(status, 1);
    assert!(stderr.contains("SPX-G170"), "{stderr}");
    let (status, _, stderr) = cli(&["fmt", dir]);
    assert_eq!(status, 0, "{stderr}");
    let app = read(&root, "src/app.spx");
    assert_eq!(app.matches("fn string_split(").count(), 1, "{app}");
    for command in [&["fmt", dir, "--check"][..], &["check", dir], &["run", dir]] {
        let (status, _, stderr) = cli(command);
        assert_eq!(status, 0, "{command:?}: {stderr}");
    }
    let alone = root.join("alone.spx");
    assert_eq!(std::fs::read_to_string(&alone).unwrap(), SHORT);
    let (status, _, stderr) = cli(&["fmt", alone.to_str().unwrap()]);
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(
        std::fs::read_to_string(&alone).unwrap(),
        semaprax::formatted(SHORT, &alone).unwrap()
    );
    let (status, _, stderr) = cli(&["fmt", alone.to_str().unwrap(), "--check"]);
    assert_eq!(status, 0, "{stderr}");
    root.close().unwrap();
}

/// `fmt` of one file prints what the Project that lists it admits; a file
/// beside the manifest that the Project does not list keeps the short text.
#[test]
fn fmt_of_one_file_of_a_project_prints_the_text_the_project_admits() {
    const SHORT: &str = "module notes.app;\n\n@id(\"notes.app.main\")\nfn main() -> i64\n{\n    let parts = string_split(str\"a,b,c\", str\",\");\n    i64_from_usize(vec_len<string>(parts))\n}\n";
    let root = fixture("project-provided-file");
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(root.join("semaprax.toml"), "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"notes\"\nversion = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n\n[modules]\nentry = \"notes.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"notes.tests\"]\n\n[exports]\nweb = []\n").unwrap();
    std::fs::write(root.join("src/app.spx"), SHORT).unwrap();
    std::fs::write(
        root.join("src/tests.spx"),
        "module notes.tests;\n\n@id(\"notes.tests.main\")\nfn main() -> i64\n{\n    0\n}\n",
    )
    .unwrap();
    std::fs::write(root.join("src/alone.spx"), SHORT).unwrap();
    let app = root.join("src/app.spx");
    let (status, _, stderr) = cli(&["fmt", app.to_str().unwrap()]);
    assert_eq!(status, 0, "{stderr}");
    let text = read(&root, "src/app.spx");
    assert_eq!(text.matches("fn string_split(").count(), 1, "{text}");
    let dir = root.to_str().unwrap();
    for command in [
        &["fmt", app.to_str().unwrap(), "--check"][..],
        &["check", dir],
    ] {
        let (status, _, stderr) = cli(command);
        assert_eq!(status, 0, "{command:?}: {stderr}");
    }
    let alone = root.join("src/alone.spx");
    assert_eq!(std::fs::read_to_string(&alone).unwrap(), SHORT);
    let (status, _, stderr) = cli(&["fmt", alone.to_str().unwrap()]);
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(
        std::fs::read_to_string(&alone).unwrap(),
        semaprax::formatted(SHORT, &alone).unwrap()
    );
    let (status, _, stderr) = cli(&["fmt", alone.to_str().unwrap(), "--check"]);
    assert_eq!(status, 0, "{stderr}");
    root.close().unwrap();
}

/// `fmt <dir>` and `fmt <dir>/semaprax.toml` format every manifest source in
/// manifest order through the same comment-preserving projection.
#[test]
fn fmt_formats_every_project_source_in_manifest_order() {
    let root = fixture("project");
    write_project(&root);
    let dir = root.to_str().unwrap();
    let manifest = root.join("semaprax.toml");

    let (status, stdout, stderr) = cli(&["fmt", dir, "--check"]);
    assert_eq!(status, 1);
    assert!(stdout.is_empty());
    assert_eq!(
        stderr,
        format!(
            "{}:7 is not canonically formatted\n{}:8 is not canonically formatted\n",
            root.join("src/app.spx").display(),
            root.join("src/tests.spx").display()
        )
    );
    assert_eq!(
        read(&root, "src/app.spx"),
        APP_DRIFTED,
        "--check never writes"
    );

    let (status, stdout, stderr) = cli(&["fmt", dir]);
    assert_eq!(status, 0, "{stderr}");
    assert!(stdout.is_empty() && stderr.is_empty());
    assert_eq!(read(&root, "src/app.spx"), APP_CANONICAL);
    assert_eq!(read(&root, "src/core.spx"), CORE_CANONICAL);
    assert_eq!(read(&root, "src/tests.spx"), TESTS_CANONICAL);

    let (status, _, stderr) = cli(&["fmt", manifest.to_str().unwrap(), "--check"]);
    assert_eq!(status, 0, "{stderr}");
    let (status, _, stderr) = cli(&["lock", manifest.to_str().unwrap(), "--write"]);
    assert_eq!(status, 0, "{stderr}");
    let (status, stdout, _) = cli(&["test", dir]);
    assert_eq!(status, 0);
    assert_eq!(stdout, b"project tests passed\n");
    let (status, stdout, _) = cli(&["run", dir]);
    assert_eq!(status, 0);
    assert_eq!(stdout, b"42\n");
    root.close().unwrap();
}

/// A parse error in one source reports that file and writes nothing, and a
/// directory without a manifest is reported as the unreadable manifest.
#[test]
fn fmt_project_failures_write_nothing() {
    let root = fixture("project-failures");
    write_project(&root);
    std::fs::write(root.join("src/app.spx"), "module notes.app;\n\nfn {\n").unwrap();
    let dir = root.to_str().unwrap();

    let (status, stdout, stderr) = cli(&["fmt", dir]);
    assert_eq!(status, 1);
    assert!(stdout.is_empty());
    assert!(stderr.starts_with("error[SPX-"), "{stderr}");
    assert!(stderr.contains("app.spx"), "{stderr}");
    assert_eq!(
        read(&root, "src/tests.spx"),
        TESTS_DRIFTED,
        "no file is rewritten when another one does not parse"
    );

    let empty = root.join("empty");
    std::fs::create_dir(&empty).unwrap();
    let (status, stdout, stderr) = cli(&["fmt", empty.to_str().unwrap()]);
    assert_eq!(status, 1);
    assert!(stdout.is_empty());
    assert!(
        stderr.starts_with("error[SPX-J102]: cannot read Project v1 manifest"),
        "{stderr}"
    );
    assert!(
        stderr.contains(&empty.join("semaprax.toml").display().to_string()),
        "{stderr}"
    );
    root.close().unwrap();
}

#[cfg(unix)]
#[test]
fn fmt_rejects_symlinked_sources_manifests_and_project_directories() {
    use std::os::unix::fs::symlink;

    let root = fixture("symlinks");
    write_project(&root);
    let source_link = root.join("source-link.spx");
    let manifest_link = root.join("manifest-link").join("semaprax.toml");
    let links = TempDir::new("fmt-links");
    let directory_link = links.join("project-link");
    std::fs::create_dir(root.join("manifest-link")).unwrap();
    symlink(root.join("src/app.spx"), &source_link).unwrap();
    symlink(root.join("semaprax.toml"), &manifest_link).unwrap();
    symlink(root.path(), &directory_link).unwrap();

    for operand in [&source_link, &manifest_link, &directory_link] {
        let before = read(&root, "src/app.spx");
        let (status, stdout, stderr) = cli(&["fmt", operand.to_str().unwrap()]);
        assert_eq!(status, 1, "{}: {stderr}", operand.display());
        assert!(stdout.is_empty());
        assert!(stderr.contains("error[SPX-J102]"), "{stderr}");
        assert!(stderr.contains("symlink or reparse point"), "{stderr}");
        assert_eq!(read(&root, "src/app.spx"), before);
    }

    std::fs::remove_file(&directory_link).unwrap();
    root.close().unwrap();
}

#[cfg(unix)]
#[test]
fn fmt_preflights_links_and_preserves_mode_and_long_names() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let root = fixture("preflight");
    write_project(&root);
    let linked = root.join("src/tests.spx");
    let other = root.join("other");
    std::fs::hard_link(&linked, &other).unwrap();
    let (status, _, err) = cli(&["fmt", root.to_str().unwrap()]);
    assert_eq!(status, 1);
    assert!(err.contains("multiply linked"), "{err}");
    assert_eq!(read(&root, "src/app.spx"), APP_DRIFTED);
    assert_eq!(read(&root, "other"), TESTS_DRIFTED);
    assert_eq!(std::fs::metadata(&linked).unwrap().nlink(), 2);
    let long = root.join(format!("{}.spx", "a".repeat(248)));
    std::fs::write(&long, COMMENTED).unwrap();
    std::fs::set_permissions(&long, std::fs::Permissions::from_mode(0o640)).unwrap();
    let old = std::fs::metadata(&long).unwrap();
    let (status, _, err) = cli(&["fmt", long.to_str().unwrap()]);
    assert_eq!(status, 0, "{err}");
    let new = std::fs::metadata(&long).unwrap();
    assert_eq!(
        (old.mode(), old.uid(), old.gid()),
        (new.mode(), new.uid(), new.gid())
    );
    assert_eq!(std::fs::read_to_string(long).unwrap(), CANONICAL);
}

fn rebuild(row: &serde_json::Value, source: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = |s: &str| {
        use std::fmt::Write as _;
        let mut text = String::from("sha256:");
        for byte in Sha256::digest(s.as_bytes()) {
            write!(&mut text, "{byte:02x}").unwrap();
        }
        text
    };
    assert_eq!(row["source_sha256"], hash(source));
    let mut rebuilt = source.to_owned();
    rebuilt.replace_range(
        row["start"].as_u64().unwrap() as usize..row["end"].as_u64().unwrap() as usize,
        row["replacement"].as_str().unwrap(),
    );
    assert_eq!(row["canonical_sha256"], hash(&rebuilt));
    rebuilt
}

#[test]
fn fmt_json_reconstructs_project_without_partial_output() {
    let root = fixture("project-json");
    write_project(&root);
    let args = ["fmt", root.to_str().unwrap(), "--check", "--json"];
    let result = cli(&args);
    assert_eq!(result, cli(&args));
    let (status, bytes, err) = result;
    assert_eq!(status, 1, "{err}");
    assert!(err.is_empty());
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(doc["schema"], "semaprax.fmt-check.v1");
    assert_eq!(doc["checked"], 3);
    assert_eq!(doc["changes"].as_array().unwrap().len(), 2);
    assert_eq!(rebuild(&doc["changes"][0], APP_DRIFTED), APP_CANONICAL);
    assert_eq!(rebuild(&doc["changes"][1], TESTS_DRIFTED), TESTS_CANONICAL);
    assert_eq!(read(&root, "src/tests.spx"), TESTS_DRIFTED);
    std::fs::write(root.join("src/tests.spx"), "invalid").unwrap();
    let (status, bytes, err) = cli(&args);
    assert_eq!(status, 1, "{err}");
    let diag: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(diag["code"], "SPX-P104");
    assert!(diag.get("changes").is_none());
    assert_eq!(read(&root, "src/app.spx"), APP_DRIFTED);
}

#[test]
fn fmt_json_handles_utf8_large_replacements_and_misuse() {
    let root = fixture("preview");
    let path = root.join("demo.spx");
    let p = path.to_str().unwrap();
    let prefix = "// 🦀λ\n".repeat(512);
    let source = format!("{prefix}{COMMENTED}");
    let canonical = format!("{prefix}{CANONICAL}");
    std::fs::write(&path, &source).unwrap();
    let args = ["fmt", p, "--check", "--json"];
    let (status, bytes, err) = cli(&args);
    assert_eq!(status, 1, "{err}");
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(rebuild(&doc["changes"][0], &source), canonical);
    println!(
        "preview_metric canonical={} json={}",
        canonical.len(),
        bytes.len()
    );
    assert!(bytes.len() < canonical.len());
    for bad in [
        vec!["fmt", p, "--json"],
        vec!["fmt", p, "--check", "--json", "--json"],
    ] {
        assert_eq!(cli(&bad).0, 2);
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    std::fs::write(&path, CANONICAL).unwrap();
    let (status, bytes, _) = cli(&args);
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(status, 0);
    assert_eq!(doc["changes"], serde_json::json!([]));
    let huge = COMMENTED.replace("only non-negative", &"x".repeat(6000));
    std::fs::write(&path, &huge).unwrap();
    let (_, bytes, _) = cli(&args);
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(doc["changes"][0]["omitted"], "replacement_too_large");
    assert!(doc["changes"][0].get("replacement").is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), huge);
}

#[test]
fn fmt_json_handles_manifest_layout() {
    let root = fixture("table-preview");
    let path = root.join("semaprax.toml");
    let source="schema = \"semaprax.manifest.v1\"\n\n[modules]\ntests = [\"fmt.tests\"]\nsources = [\"src/app.spx\", \"src/tests.spx\"]\nentry = \"fmt.app\"\n\n[package]\nversion = \"0.1.0\"\nname = \"fmt-layout\"\n\n[exports]\nweb = [\"fmt.app.main\"]\n";
    std::fs::write(&path, source).unwrap();
    let (status, bytes, err) = cli(&[
        "fmt",
        "--manifest",
        path.to_str().unwrap(),
        "--check",
        "--json",
    ]);
    assert_eq!(status, 1, "{err}");
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(rebuild(&doc["changes"][0],source),"schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"fmt-layout\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"fmt.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"fmt.tests\"]\n\n[exports]\nweb = [\"fmt.app.main\"]\n");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
}

#[cfg(unix)]
#[test]
fn fmt_terminal_controls_and_json_paths_are_distinct() {
    let root = fixture("terminal");
    let path = root.join("λ\u{1b}[0m\u{202e}\nfile.spx");
    let p = path.to_str().unwrap();
    for exists in [false, true] {
        if exists {
            std::fs::write(&path, COMMENTED).unwrap();
        }
        let (status, _, err) = cli(&["fmt", p, "--check"]);
        assert_eq!(status, 1);
        assert!(err.contains("λ\\u{1b}[0m\\u{202e}\\nfile.spx"), "{err:?}");
        assert_eq!(err.lines().count(), 1);
        assert!(!err.contains(['\u{1b}', '\u{202e}']));
        let (_, bytes, stderr) = cli(&["fmt", p, "--check", "--json"]);
        assert!(stderr.is_empty());
        let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            if exists {
                &doc["changes"][0]["path"]
            } else {
                &doc["path"]
            },
            p
        );
    }
    let (status, _, err) = cli(&["fmt", "--bad\n\u{1b}"]);
    assert_eq!(status, 2);
    assert_eq!(
        err,
        "unknown fmt option `--bad\\n\\u{1b}`\nhint: run `semaprax fmt --help` for usage\n"
    );
    assert!(!err.contains('\u{1b}'));
    let diag =
        semaprax::diagnostic::Diagnostic::io("SPX-I001", "λ\u{9b}\r").with_help("a\u{202d}b");
    assert_eq!(
        diag.to_string(),
        "error[SPX-I001]: λ\\u{9b}\\r\n  help: a\\u{202d}b"
    );
    let doc: serde_json::Value = serde_json::from_str(&diag.json()).unwrap();
    assert_eq!(doc["message"], "λ\u{9b}\r");
    assert_eq!(doc["help"], "a\u{202d}b");
}

fn success(args: &[&str]) -> String {
    let (status, out, err) = cli(args);
    assert_eq!(status, 0, "{args:?} {err}");
    String::from_utf8(out).unwrap()
}

fn projection(args: &[&str]) -> serde_json::Value {
    serde_json::from_str(&success(args)).unwrap()
}

#[test]
fn unusual_identity_survives_all_projections() {
    let root = fixture("unusual-id");
    let file = root.join("demo.spx");
    let p = file.to_str().unwrap();
    let source = r#"module view;
variant Flag {
    @id("`x`")
    On,
    Off,
}
@id("7λ\u{a}```\u{a}end\u{9}\\n\"")
fn main() -> i64
    ensures "a`b" == "a`b"
{ 1 }
"#;
    std::fs::write(&file, source).unwrap();
    let graph = success(&["graph", p]);
    success(&["fmt", p]);
    success(&["fmt", p, "--check"]);
    assert_eq!(graph, success(&["graph", p]));
    let text = success(&["query", p, "--id", "7λ"]);
    assert_eq!(
        text,
        "function\t7λ\\n```\\nend\\t\\\\n\"\tfn main() -> i64\n"
    );
    let query = projection(&["query", p, "--id", "7λ", "--json"]);
    let doc = projection(&["doc", p, "--json"]);
    let entry = &query["matches"][0];
    assert_eq!(entry["id"], "7λ\n```\nend\t\\n\"");
    assert_eq!(query["filters"]["id_prefix"], "7λ");
    assert_eq!(doc["revision"], query["revision"]);
    assert_eq!(doc["declarations"][1]["id"], entry["id"]);
    assert_eq!(doc["declarations"][1]["signature"], entry["signature"]);
    assert_eq!(doc["declarations"][0]["members"][0]["id"], "`x`");
    let markdown = success(&["doc", p]);
    let signature = entry["signature"].as_str().unwrap();
    assert!(markdown.contains(&format!("````spx\n{signature}````\n")));
    assert!(markdown.contains("- Identity: ````7λ\\n```\\nend\\t\\\\n\"```` (persistent)"));
    assert!(markdown.contains("- `On` — `` `x` ``"));
    assert!(markdown.contains("- Ensures: ``\"a`b\" == \"a`b\"``"));
}

#[test]
fn commented_project_projections_bind_exact_source_and_keep_columns() {
    let root = fixture("projection-comments");
    write_project(&root);
    let p = root.to_str().unwrap();
    let app = root.join("src/app.spx");
    let source = APP_CANONICAL.replace("notes.app.main", "`notes\tmain`");
    std::fs::write(&app, &source).unwrap();
    std::fs::write(root.join("src/tests.spx"), TESTS_CANONICAL).unwrap();
    let text = success(&["query", p, "--name", "main"]);
    assert_eq!(text,"src/app.spx\tfunction\t`notes\\tmain`\tfn main() -> i64\nsrc/tests.spx\tfunction\tnotes.tests.main\tfn main() -> i64\n");
    let markdown = success(&["doc", p]);
    assert!(markdown.contains("Identity: `` `notes\\tmain` `` (persistent)"));
    assert!(markdown.contains("Adds two numbers."));
    let revisions = || {
        let q = projection(&["query", p, "--name", "main", "--json"]);
        let d = projection(&["doc", p, "--json"]);
        assert_eq!(q["matches"][0]["id"], "`notes\tmain`");
        assert_eq!(q["project_revision"], d["project_revision"]);
        assert_eq!(q["graph_revision"], d["graph_digest"]);
        for (i, j) in [(0, 0), (1, 2)] {
            assert_eq!(
                q["matches"][i]["source_revision"],
                d["modules"][j]["source_revision"]
            );
        }
        q
    };
    let before = revisions();
    std::fs::write(&app, source.replace("the answer", "only a note")).unwrap();
    let after = revisions();
    assert_ne!(before["project_revision"], after["project_revision"]);
    assert_ne!(
        before["matches"][0]["source_revision"],
        after["matches"][0]["source_revision"]
    );
    assert_eq!(before["matches"][1], after["matches"][1]);
    std::fs::write(&app, "invalid").unwrap();
    // Query reserves stdout for complete results even with --json.
    let (status, bytes, err) = cli(&["query", p, "--json"]);
    assert_eq!(status, 1);
    assert!(bytes.is_empty());
    assert!(err.contains("error[SPX-"), "{err}");
    assert!(!err.contains("SPX-V213"), "{err}");
}

#[test]
fn edits_are_opt_in_read_only_and_fail_closed_across_a_project() {
    let root = fixture("edits");
    write_project(&root);
    let p = root.to_str().unwrap();
    let args = ["fmt", p, "--check", "--edits"];
    let result = cli(&args);
    assert_eq!(result, cli(&args));
    let (status, bytes, err) = result;
    assert_eq!(status, 1, "{err}");
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(doc["schema"], "semaprax.fmt-edits.v1");
    assert_eq!(doc["checked"], 3);
    assert_eq!(doc["max_edits"], 64);
    assert_eq!(doc["changes"].as_array().unwrap().len(), 2);
    for (i, (source, expected)) in [
        (APP_DRIFTED, APP_CANONICAL),
        (TESTS_DRIFTED, TESTS_CANONICAL),
    ]
    .iter()
    .enumerate()
    {
        let mut rebuilt = source.to_string();
        for edit in doc["changes"][i]["edits"].as_array().unwrap().iter().rev() {
            rebuilt.replace_range(
                edit[0].as_u64().unwrap() as usize..edit[1].as_u64().unwrap() as usize,
                edit[2].as_str().unwrap(),
            );
        }
        assert_eq!(&rebuilt, expected);
    }
    assert_eq!(cli(&["fmt", p, "--edits"]).0, 2);
    assert_eq!(cli(&["fmt", p, "--check", "--json", "--edits"]).0, 2);
    assert_eq!(cli(&["fmt", p, "--check", "--edits", "--json"]).0, 2);
    assert_eq!(read(&root, "src/app.spx"), APP_DRIFTED);
    assert_eq!(read(&root, "src/tests.spx"), TESTS_DRIFTED);
    success(&["fmt", p]);
    assert_eq!(projection(&args)["changes"], serde_json::json!([]));
    std::fs::write(root.join("src/tests.spx"), "invalid").unwrap();
    std::fs::write(root.join("src/app.spx"), APP_DRIFTED).unwrap();
    let (status, bytes, _) = cli(&args);
    assert_eq!(status, 1);
    let diagnostic: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(diagnostic["code"], "SPX-P104");
    assert!(diagnostic.get("changes").is_none());
    assert_eq!(read(&root, "src/app.spx"), APP_DRIFTED);
}

#[test]
fn rejected_scalar_help_preserves_byte_spans_and_scalar_columns() {
    let dir = fixture("scalar-help");
    let file = dir.join("demo.spx");
    let p = file.to_str().unwrap();
    let prefix = "module demo;\nfn main() -> i64 { let face = '😀'; let ";
    for c in ['π', '𝑥', 'п', '\u{301}', '\u{200b}', '\u{feff}', '\u{202e}'] {
        let start = format!("{prefix}a");
        std::fs::write(&file, format!("{start}{c} = 4; 4 }}\n")).unwrap();
        let (status, bytes, err) = cli(&["check", p, "--json"]);
        assert_eq!(status, 1, "{err}");
        let d: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(d["code"], "SPX-P001");
        assert_eq!(d["message"], format!("unexpected character `{c}`"));
        assert_eq!(
            d["location"],
            serde_json::json!({"line":2,"column":start.lines().nth(1).unwrap().chars().count()+1,"start":start.len(),"end":start.len()+c.len_utf8()})
        );
        let code = format!("U+{:04X}", c as u32);
        let help = d["help"].as_str().unwrap();
        assert!(help.contains(&code));
        if matches!(c, '\u{200b}' | '\u{feff}' | '\u{202e}') {
            assert!(help.contains("inspect"));
        } else {
            assert!(
                help.contains("[A-Za-z_][A-Za-z0-9_]*") && help.contains("literals and comments")
            );
        }
        let (status, _, text) = cli(&["check", p]);
        assert_eq!(status, 1);
        assert!(text.contains(&code), "{text}");
        assert!(!text.contains('\u{202e}'));
    }
    for (input, expected) in [
        (
            "\u{feff}module demo;",
            Some("remove the UTF-8 byte-order mark before the `module` header"),
        ),
        ("#", None),
    ] {
        std::fs::write(&file, input).unwrap();
        let (_, bytes, _) = cli(&["check", p, "--json"]);
        let d: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(d["code"], "SPX-P001");
        assert_eq!(d["help"].as_str(), expected);
    }
    std::fs::write(&file,"module demo;\n// π and 𝑥\n@id(\"demo.main\")\nfn main() -> i64 { let x_2 = 4; if 'π' == '\\u{3c0}' { x_2 } else { 0 } }\n").unwrap();
    success(&["check", p]);
    let graph = success(&["graph", p]);
    success(&["fmt", p]);
    success(&["fmt", p, "--check"]);
    assert_eq!(graph, success(&["graph", p]));
}

#[test]
fn batch_preview_is_portable_and_covers_unchanged_files() {
    let a = fixture("batch");
    let b = fixture("longer-absolute-batch-root");
    write_project(&a);
    write_project(&b);
    let response = |path: &std::path::Path| {
        let (status, bytes, err) = cli(&["fmt", path.to_str().unwrap(), "--check", "--batch"]);
        assert_eq!(status, 1, "{err}");
        assert!(err.is_empty());
        bytes
    };
    let bytes = response(&a);
    assert_eq!(bytes, response(&b.join("semaprax.toml")));
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(doc["schema"], "semaprax.fmt-batch.v1");
    assert_eq!(doc["checked"], 3);
    assert_eq!(doc["changes"].as_array().unwrap().len(), 2);
    assert_eq!(doc["changes"][0][0], 0);
    assert_eq!(doc["changes"][1][0], 2);
    assert_ne!(doc["source_sha256"], doc["canonical_sha256"]);
    assert!(!String::from_utf8(bytes.clone()).unwrap().contains(".spx"));
    let p = a.to_str().unwrap();
    for args in [
        vec!["fmt", p, "--batch"],
        vec!["fmt", p, "--check", "--edits", "--batch"],
        vec!["fmt", p, "--check", "--batch", "--json"],
        vec!["fmt", "standalone.spx", "--check", "--batch"],
        vec!["fmt", "--manifest", "semaprax.toml", "--check", "--batch"],
    ] {
        assert_eq!(cli(&args).0, 2, "{args:?}");
    }
    assert_eq!(read(&a, "src/app.spx"), APP_DRIFTED);
    assert_eq!(read(&a, "src/tests.spx"), TESTS_DRIFTED);
    let manifest = a.join("semaprax.toml");
    std::fs::write(
        &manifest,
        PROJECT_MANIFEST.replace("\"notes\"", "\"more-notes\""),
    )
    .unwrap();
    let renamed: serde_json::Value = serde_json::from_slice(&response(&a)).unwrap();
    assert_ne!(doc["source_sha256"], renamed["source_sha256"]);
    assert_ne!(doc["canonical_sha256"], renamed["canonical_sha256"]);
    std::fs::write(&manifest, PROJECT_MANIFEST).unwrap();
    std::fs::write(
        a.join("src/core.spx"),
        CORE_CANONICAL.replace("two numbers", "two inputs"),
    )
    .unwrap();
    let changed: serde_json::Value = serde_json::from_slice(&response(&a)).unwrap();
    assert_eq!(doc["changes"], changed["changes"]);
    assert_ne!(doc["source_sha256"], changed["source_sha256"]);
    assert_ne!(doc["canonical_sha256"], changed["canonical_sha256"]);
    std::fs::write(a.join("src/tests.spx"), "invalid").unwrap();
    let invalid: serde_json::Value = serde_json::from_slice(&response(&a)).unwrap();
    assert_eq!(invalid["code"], "SPX-P104");
    assert!(invalid.get("changes").is_none());
    assert_eq!(read(&a, "src/app.spx"), APP_DRIFTED);
    let q = b.to_str().unwrap();
    success(&["fmt", q]);
    let clean = projection(&["fmt", q, "--check", "--batch"]);
    assert_eq!(clean["changes"], serde_json::json!([]));
    assert_eq!(clean["source_sha256"], doc["canonical_sha256"]);
}
