//! Real-toolchain regression coverage for `stable-dispatch-order-v1`.
//!
//! The candidate orderer is shared by public and hidden overlays. These tests
//! prove stable tie handling and a strict-comparison negative control through
//! Rust, TypeScript, and SEMAPRAX.

use super::*;

const TASK: HeldOutTask = HeldOutTask {
    source: "stable-dispatch-order-v1",
    category: "greenfield",
    summary: "stable dispatch ordering candidate regression control",
};

#[test]
#[cfg_attr(target_os = "windows", ignore = "requires Unix toolchain")]
fn stable_dispatch_order_v1_correct_candidates_pass_public_and_hidden_in_all_ports() {
    let directory = scratch("stable-dispatch-correct");
    TASK.copy_to(&directory);
    let (result, output) = TASK.run_all_ports(&directory, "stable-dispatch-correct");
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report = document(&output);
    for language in ["rust", "typescript", "semaprax-project"] {
        let record = result_for(&report, &format!("stable-dispatch-correct::{language}"));
        assert_eq!(record["status"], "ok", "{record}");
        assert_eq!(record["public"]["passed"], true, "{record}");
        assert_eq!(record["hidden"]["passed"], true, "{record}");
        assert_eq!(record["leak_check"], "ok", "{record}");
    }
}

#[test]
#[cfg_attr(target_os = "windows", ignore = "requires Unix toolchain")]
fn strict_comparison_dispatch_candidate_passes_public_but_fails_hidden_in_all_ports() {
    let directory = scratch("stable-dispatch-strict-comparisons");
    TASK.copy_to(&directory);
    let task = directory.join("task");
    for path in [
        task.join("public/rust/candidate.rs"),
        task.join("public/typescript/candidate.ts"),
        task.join("public/semaprax/src/candidate.spx"),
    ] {
        let source = std::fs::read_to_string(&path).unwrap();
        assert!(
            source.contains("<="),
            "mutation target missing: {}",
            path.display()
        );
        std::fs::write(path, source.replace("<=", "<")).unwrap();
    }

    let (result, output) = TASK.run_all_ports(&directory, "stable-dispatch-strict-comparisons");
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    let report = document(&output);
    for language in ["rust", "typescript", "semaprax-project"] {
        let record = result_for(
            &report,
            &format!("stable-dispatch-strict-comparisons::{language}"),
        );
        assert_eq!(record["public"]["passed"], true, "{language}: {record}");
        assert_eq!(record["hidden"]["passed"], false, "{language}: {record}");
        assert_eq!(record["leak_check"], "ok", "{language}: {record}");
        assert_eq!(record["status"], "failed", "{language}: {record}");
    }
}
