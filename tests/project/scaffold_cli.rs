use semaprax::project::{
    derive_project_scaffold_v1, derive_project_scaffold_v1_with_layout, ScaffoldLayout,
};
use std::path::PathBuf;
use std::process::{Command, Output};

fn invoke(arguments: &[&str]) -> (Output, PathBuf) {
    let root = crate::temp_dir::reserve_in(&std::env::temp_dir(), "project-scaffold-cli");
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(arguments)
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    (output, root)
}

fn expected(name: &str) -> Vec<u8> {
    let artifact = derive_project_scaffold_v1(name, "calculator").unwrap();
    artifact.canonical_bytes()
}

#[test]
fn public_cli_prints_the_library_capsule_for_the_library_template() {
    let (output, root) = invoke(&[
        "project-scaffold",
        "--name",
        "demo-project",
        "--template",
        "library",
    ]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(
        output.stdout,
        derive_project_scaffold_v1("demo-project", "library")
            .unwrap()
            .canonical_bytes()
    );
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn public_cli_prints_the_service_capsule_for_the_service_template_under_tables_layout() {
    let (output, root) = invoke(&[
        "project-scaffold",
        "--name",
        "demo-project",
        "--template",
        "service",
        "--layout",
        "tables",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert_eq!(
        output.stdout,
        derive_project_scaffold_v1_with_layout("demo-project", "service", ScaffoldLayout::Tables)
            .unwrap()
            .canonical_bytes()
    );
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn public_cli_refuses_the_service_template_under_the_default_frozen_layout() {
    let (output, root) = invoke(&[
        "project-scaffold",
        "--name",
        "demo-project",
        "--template",
        "service",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("SPX-J115"), "{stderr}");
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn public_cli_prints_only_the_exact_replayable_capsule() {
    for arguments in [
        &["project-scaffold", "--name", "demo-project"][..],
        &[
            "project-scaffold",
            "--template",
            "calculator",
            "--name",
            "demo-project",
        ][..],
        &[
            "project-scaffold",
            "--name",
            "demo-project",
            "--template",
            "calculator",
        ][..],
    ] {
        let (output, root) = invoke(arguments);
        assert!(output.status.success(), "{arguments:?}");
        assert!(output.stderr.is_empty(), "{arguments:?}");
        assert_eq!(output.stdout, expected("demo-project"), "{arguments:?}");
        std::fs::remove_dir(root).unwrap();
    }
}

#[test]
fn malformed_options_fail_before_capsule_output_or_activity() {
    for arguments in [
        &["project-scaffold"][..],
        &["project-scaffold", "--name"][..],
        &["project-scaffold", "--template"][..],
        &["project-scaffold", "--unknown", "value"][..],
        &["project-scaffold", "--name", "one", "--name", "two"][..],
        &[
            "project-scaffold",
            "--template",
            "calculator",
            "--template",
            "calculator",
            "--name",
            "demo-project",
        ][..],
    ] {
        let (output, root) = invoke(arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
        assert!(!output.stderr.is_empty(), "{arguments:?}");
        std::fs::remove_dir(root).unwrap();
    }
}

#[test]
fn semantic_and_capacity_failures_publish_no_partial_document() {
    for (name, code) in [
        ("Bad_Name".to_owned(), "SPX-J115"),
        ("a".repeat(65), "SPX-J116"),
    ] {
        let (output, root) = invoke(&["project-scaffold", "--name", &name]);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(code), "{stderr}");
        std::fs::remove_dir(root).unwrap();
    }
}

#[test]
fn public_cli_emits_the_table_layout_capsule_with_layout_tables() {
    let (output, root) = invoke(&[
        "project-scaffold",
        "--name",
        "demo-project",
        "--layout",
        "tables",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let expected = derive_project_scaffold_v1_with_layout(
        "demo-project",
        "calculator",
        ScaffoldLayout::Tables,
    )
    .unwrap()
    .canonical_bytes();
    assert_eq!(output.stdout, expected);
    // The default output is the frozen capsule, distinct from the table one.
    assert_ne!(output.stdout, expected_default("demo-project"));
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn a_bad_layout_value_fails_before_any_output() {
    let (output, root) = invoke(&[
        "project-scaffold",
        "--name",
        "demo-project",
        "--layout",
        "bogus",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("layout must be frozen or tables"));
    std::fs::remove_dir(root).unwrap();
}

fn expected_default(name: &str) -> Vec<u8> {
    derive_project_scaffold_v1(name, "calculator")
        .unwrap()
        .canonical_bytes()
}

#[test]
fn public_cli_current_guidance_is_exact_replayable_and_inert() {
    let (output, root) = invoke(&[
        "project-scaffold",
        "--name",
        "current-guide",
        "--layout",
        "current",
    ]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let expected = derive_project_scaffold_v1_with_layout(
        "current-guide",
        "calculator",
        ScaffoldLayout::Current,
    )
    .unwrap();
    assert_eq!(output.stdout, expected.canonical_bytes());
    let replayed = semaprax::project::replay_project_scaffold_v1(
        "current-guide",
        "calculator",
        &output.stdout,
        expected.digest(),
    )
    .unwrap();
    assert_eq!(replayed.canonical_bytes(), output.stdout);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    std::fs::remove_dir(root).unwrap();
}
