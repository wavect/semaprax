//! `size` may be called in a loop on `One` but not on `Nest`. Only the class of
//! the receiver tells them apart, so every route that accepts or reports on a
//! program must refuse the call, not only those that run it. The language
//! server and the MCP tools have the same case in their own suites.

use crate::temp_dir::TempDir;
use semaprax::{format, parse, verify};
use std::path::Path;
use std::process::Command;

const MIXED: &str = include_str!("receiver_class.spx.txt");

/// The command refuses the call of `Nest.size` and names its place.
fn refuses(directory: &Path, arguments: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(arguments.split(' '))
        .current_dir(directory)
        .output()
        .unwrap();
    let shown = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.status.success(), "{arguments}: {shown}");
    for part in ["SPX-T252", "method `size`", "receiver class `Nest`"] {
        assert!(shown.contains(part), "{arguments}: {shown}");
    }
}

#[test]
fn every_file_route_refuses_a_receiver_that_does_not_qualify() {
    let directory = TempDir::new("receiver-class-file");
    let source =
        format!("module app.mixed;\n{MIXED}@id(\"app.main\")\nfn main() -> i64 {{ sum() }}\n");
    std::fs::write(directory.join("mixed.spx"), &source).unwrap();
    for arguments in [
        "check mixed.spx",
        "check mixed.spx --json",
        "run mixed.spx",
        "run mixed.spx --native",
        "build mixed.spx --target native -o native.out",
        "build mixed.spx --target web -o web.out",
        "graph mixed.spx",
        "query mixed.spx",
        "doc mixed.spx",
        "properties mixed.spx",
        "capability-manifest mixed.spx",
        "package-report mixed.spx",
        "ui-schema mixed.spx",
        "webapp mixed.spx -o app.out",
    ] {
        refuses(&directory, arguments);
    }
    for output in ["native.out", "web.out", "app.out"] {
        assert!(!directory.join(output).exists(), "{output}");
    }
    // The receiver that qualifies passes the same routes.
    let one = source.replace(
        "let nest = Nest { pair: Pair { a: 1 } };",
        "let nest = One { n: 1 };",
    );
    assert_ne!(one, source);
    let program = parse(&one, "mixed.spx").unwrap();
    assert!(verify::verify(&program).is_empty());
    directory.close().unwrap();
}

/// Reports read a program that nothing runs, so the shared verifier is the only
/// check between them and a program that does not compile.
#[test]
fn every_report_command_refuses_a_receiver_that_does_not_qualify() {
    let directory = TempDir::new("receiver-class-report");
    let source =
        format!("module app.mixed;\n{MIXED}@id(\"app.main\")\nfn main() -> i64 {{ sum() }}\n");
    std::fs::write(directory.join("mixed.spx"), &source).unwrap();
    for arguments in [
        "abi-report mixed.spx --function sum",
        "assurance-diff mixed.spx mixed.spx --profile report-only",
        "assurance-manifest mixed.spx",
        "assurance-policy mixed.spx --profile report-only",
        "c-header mixed.spx --function sum",
        "compact graph mixed.spx",
        "context mixed.spx x.sum",
        "cxx-package mixed.spx --function sum",
        "cxx-shim mixed.spx --function sum",
        "freestanding-object mixed.spx",
        "hygienic-gen mixed.spx",
        "interpret mixed.spx --function sum",
        "interpret-strings mixed.spx --function sum",
        "openapi mixed.spx --function sum",
        "package report mixed.spx",
        "plugin-manifest mixed.spx",
        "properties mixed.spx --guided x.sum",
        "protocol-check mixed.spx",
        "region-report mixed.spx",
        "simd-report mixed.spx",
    ] {
        refuses(&directory, arguments);
    }
    directory.close().unwrap();
}

/// A module without `main` keeps `SPX-T105` and still shows the refusal, for
/// the callers that look past a missing `main`.
#[test]
fn a_module_without_main_is_refused_too() {
    let program = parse(&format!("module app.mixed;\n{MIXED}"), "mixed.spx").unwrap();
    let found = verify::verify(&program);
    let codes = found.iter().map(|item| item.code).collect::<Vec<_>>();
    assert_eq!(codes, ["SPX-T105", "SPX-T252"], "{found:?}");
    assert!(found[1].span.is_some());
}

#[test]
fn every_project_route_refuses_a_receiver_that_does_not_qualify() {
    let directory = TempDir::new("receiver-class-project");
    let root = std::fs::canonicalize(directory.path()).unwrap();
    let made = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["new", "demo"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let core = root.join("demo/src/core.spx");
    let text = format!("{}{MIXED}", std::fs::read_to_string(&core).unwrap());
    std::fs::write(&core, format::canonical(&parse(&text, "core.spx").unwrap())).unwrap();
    for arguments in [
        "check demo",
        "check demo --json",
        "run demo",
        "test demo",
        "test demo --json",
        "build demo --target native -o native.out",
        "build demo --target web -o web.out",
        "doc demo",
        "query demo",
    ] {
        refuses(&root, arguments);
    }
    for output in ["native.out", "web.out"] {
        assert!(!root.join(output).exists(), "{output}");
    }
    directory.close().unwrap();
}
