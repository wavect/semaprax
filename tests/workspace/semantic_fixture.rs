//! Inputs shared by semantic workspace proposal tests.
use super::patch_fixture::canonical;
use super::temp_dir::TempDir;
use semaprax::{semantic_workspace, workspace};
use std::fs::{File, OpenOptions};
use std::path::Path;

pub(super) fn initialize(label: &str, sources: &[(&str, &str)]) -> (TempDir, String) {
    let root = TempDir::new(label);
    let mut files = Vec::new();
    for &(path, source) in sources {
        write_source(&root, path, source);
        files.push(serde_json::json!({"path": path}));
    }
    let path_set = root.join("paths.json");
    let files = serde_json::to_string(&files).unwrap();
    std::fs::write(
        &path_set,
        format!("{{\"schema\":\"semaprax.workspace-semantic-path-set.v1\",\"files\":{files}}}\n"),
    )
    .unwrap();
    let revision = semantic_workspace::initialize(&root, &path_set).unwrap();
    (root, revision)
}

pub(super) fn ordinary_workspace() -> TempDir {
    let ordinary = TempDir::new("ordinary-operations-mode");
    initialize_ordinary(&ordinary, &ordinary.join("paths.json"));
    ordinary
}

pub(super) fn initialize_ordinary(ordinary: &Path, path_set: &Path) -> String {
    for (path, source) in [
        (
            "a/provider.spx",
            "module ordinary.provider; @id(\"ordinary.provider.main\") fn main()->i64{0}",
        ),
        (
            "z/app.spx",
            "module ordinary.app; @id(\"ordinary.app.main\") fn main()->i64{1}",
        ),
    ] {
        write_source(ordinary, path, source);
    }
    std::fs::write(
        path_set,
        "{\"schema\":\"semaprax.workspace-path-set.v1\",\"files\":[{\"path\":\"a/provider.spx\"},{\"path\":\"z/app.spx\"}]}\n",
    )
    .unwrap();
    workspace::initialize(ordinary, path_set).unwrap()
}

pub(super) fn lock(root: &Path) -> File {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join(".semaprax-workspace/LOCK"))
        .unwrap()
}

pub(super) fn write_source(root: &Path, path: &str, source: &str) {
    let destination = root.join(path);
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    std::fs::write(destination, canonical(source, path)).unwrap();
}

pub(super) fn json(value: &str) -> String {
    serde_json::to_string(value).unwrap()
}

pub(super) fn inventory(root: &Path) -> Vec<(String, &'static str, Vec<u8>)> {
    fn visit(root: &Path, current: &Path, output: &mut Vec<(String, &'static str, Vec<u8>)>) {
        let mut paths = std::fs::read_dir(current)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        paths.sort();
        for path in paths {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let metadata = std::fs::symlink_metadata(&path).unwrap();
            if metadata.is_dir() {
                output.push((relative, "directory", Vec::new()));
                visit(root, &path, output);
            } else if metadata.is_file() {
                output.push((relative, "file", std::fs::read(path).unwrap()));
            } else {
                output.push((relative, "other", Vec::new()));
            }
        }
    }
    let mut output = Vec::new();
    visit(root, root, &mut output);
    output
}

/// Check every short prefix and each supplied excess length. The expected
/// usage comes from the test, independently of the compiler's command table.
#[track_caller]
pub(super) fn assert_arity(command: &str, usage: &str, excess: &[&str]) {
    let required = usage.split_ascii_whitespace().count();
    assert!(excess.len() > required);
    let expected = format!(
        "{command} requires exactly {usage}\nhint: run `semaprax {command} --help` for usage\n"
    );
    for count in (0..=excess.len()).filter(|&count| count != required) {
        let args = &excess[..count];
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg(command)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{command} {args:?}");
        assert!(output.stdout.is_empty(), "{command} {args:?}");
        assert_eq!(
            std::str::from_utf8(&output.stderr).unwrap(),
            expected,
            "{command} {args:?}"
        );
    }
}
