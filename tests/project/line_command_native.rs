//! Project v7 multi-module native line-command product evidence.

use crate::command_fixture::{build, fixture, run, LINES};
use std::process::Command;

#[cfg(not(windows))]
fn run_node(path: &std::path::Path, arguments: &[&str], stdin: &[u8]) -> std::process::Output {
    crate::command_fixture::run_with_input(Command::new("node").arg(path).args(arguments), stdin)
}

#[test]
fn project_v7_builds_and_runs_the_real_multimodule_line_filter() {
    if Command::new("clang").arg("--version").output().is_err() {
        return;
    }
    let project = fixture(LINES);
    let output = project.path().join("spxgrep-lines");
    let built = build(&project, "native", &output);
    assert!(
        built.status.success(),
        "Project v7 native build failed: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    let executable = output.with_extension(std::env::consts::EXE_EXTENSION);

    let input = b"alpha\nbeta\0\nalphabet";
    let matched = run(&executable, &["alpha"], input);
    assert_eq!(matched.status.code(), Some(0));
    assert_eq!(matched.stdout, b"alpha\nalphabet");
    assert!(matched.stderr.is_empty());

    let missed = run(&executable, &["absent"], input);
    assert_eq!(missed.status.code(), Some(1));
    assert!(missed.stdout.is_empty());
    assert!(missed.stderr.is_empty());

    let usage = run(&executable, &[], &[]);
    assert_eq!(usage.status.code(), Some(1));
    assert!(usage.stdout.is_empty());
    assert_eq!(usage.stderr, b"usage: spxgrep-lines <needle>\n");
}

#[test]
fn project_v7_cross_module_borrow_boundary_rejects_owned_text() {
    let project = fixture(LINES);
    let hostile = r#"module spxgrep_lines.filter;

@id("spxgrep-lines.contains")
fn contains(input: own str, needle: borrow str) -> bool
{
    str_contains(input, needle)
}

"#;
    let path = project.path().join("src/filter.spx");
    let ast = semaprax::parse(hostile, &path).unwrap();
    std::fs::write(&path, semaprax::format::canonical(&ast)).unwrap();
    let output = project.path().join("must-not-publish");
    let rejected = build(&project, "native", &output);
    assert!(!rejected.status.success());
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains("SPX-G172"),
        "{}",
        String::from_utf8_lossy(&rejected.stderr)
    );
    assert!(!output.exists());
}

#[test]
fn project_v6_cannot_downgrade_a_reachable_v7_operation_closure() {
    let project = fixture(LINES);
    let manifest_path = project.manifest();
    let manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .replace("semaprax.project.v7", "semaprax.project.v6")
        .replace("line-command-io.v1", "language-command-io.v1");
    std::fs::write(&manifest_path, manifest).unwrap();
    let output = project.path().join("must-not-publish-v6");
    let rejected = build(&project, "native", &output);
    assert!(!rejected.status.success());
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains("SPX-W114")
            && String::from_utf8_lossy(&rejected.stderr).contains(
                "Language Command I/O v1 cannot reach byte_range, stdout_append, or stderr_append"
            ),
        "{}",
        String::from_utf8_lossy(&rejected.stderr)
    );
    assert!(!output.exists());
    assert!(!output
        .with_extension(std::env::consts::EXE_EXTENSION)
        .exists());
}

#[cfg(not(windows))]
#[test]
fn project_v7_npm_package_runs_the_same_multimodule_line_filter() {
    let node = Command::new("node")
        .arg("--version")
        .output()
        .expect("Project v7 npm product evidence requires Node");
    assert!(
        node.status.success(),
        "Node is unavailable for Project v7 evidence"
    );
    let project = fixture(LINES);
    let package = project.path().join("package");
    let built = build(&project, "npm", &package);
    assert!(
        built.status.success(),
        "Project v7 npm build failed: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    let adapter = package.join("semaprax.command.js");
    let input = b"alpha\nbeta\0\nalphabet";
    let matched = run_node(&adapter, &["alpha"], input);
    assert_eq!(matched.status.code(), Some(0));
    assert_eq!(matched.stdout, b"alpha\nalphabet");
    assert!(matched.stderr.is_empty());

    let missed = run_node(&adapter, &["absent"], input);
    assert_eq!(missed.status.code(), Some(1));
    assert!(missed.stdout.is_empty());
    assert!(missed.stderr.is_empty());
}

#[cfg(windows)]
#[test]
fn project_v7_npm_publication_fails_closed_without_windows_authority() {
    let project = fixture(LINES);
    let package = project.path().join("package");
    let rejected = build(&project, "npm", &package);
    assert!(!rejected.status.success());
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains(
            "error[SPX-W120]: useful-data npm publication requires safe handle-relative Windows authority"
        ),
        "{}",
        String::from_utf8_lossy(&rejected.stderr)
    );
    assert!(!package.exists());
}
