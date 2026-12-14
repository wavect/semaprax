//! Real-toolchain regression coverage for `booking-window-conflict-v1`.
//!
//! The task's candidate lives in a module shared by the public and hidden
//! scratch trees. These tests prove both the committed correct candidates and
//! the intended inclusive-end negative control through all three ports.

use super::*;

const TASK: HeldOutTask = HeldOutTask {
    source: "booking-window-conflict-v1",
    category: "repair",
    summary: "half-open booking-window candidate regression control",
};

#[test]
#[cfg_attr(target_os = "windows", ignore = "requires Unix toolchain")]
fn booking_window_conflict_v1_correct_candidates_pass_public_and_hidden_in_all_ports() {
    let directory = scratch("booking-window-correct");
    TASK.copy_to(&directory);
    let (result, output) = TASK.run_all_ports(&directory, "booking-window-correct");
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report = document(&output);
    for language in ["rust", "typescript", "semaprax-project"] {
        let record = result_for(&report, &format!("booking-window-correct::{language}"));
        assert_eq!(record["status"], "ok", "{record}");
        assert_eq!(record["public"]["passed"], true, "{record}");
        assert_eq!(record["hidden"]["passed"], true, "{record}");
        assert_eq!(record["leak_check"], "ok", "{record}");
    }
}

#[test]
#[cfg_attr(target_os = "windows", ignore = "requires Unix toolchain")]
fn inclusive_end_booking_candidate_passes_public_but_fails_hidden_in_all_ports() {
    let directory = scratch("booking-window-inclusive-end");
    let task = TASK.copy_to(&directory);

    for (path, expected, replacement) in [
        (
            task.join("public/rust/candidate.rs"),
            "a_start < b_end && b_start < a_end",
            "a_start <= b_end && b_start <= a_end",
        ),
        (
            task.join("public/typescript/candidate.ts"),
            "aStart < bEnd && bStart < aEnd",
            "aStart <= bEnd && bStart <= aEnd",
        ),
        (
            task.join("public/semaprax/src/candidate.spx"),
            "a_start < b_end && b_start < a_end",
            "a_start <= b_end && b_start <= a_end",
        ),
    ] {
        let source = std::fs::read_to_string(&path).unwrap();
        assert!(
            source.contains(expected),
            "mutation target missing: {}",
            path.display()
        );
        std::fs::write(path, source.replacen(expected, replacement, 1)).unwrap();
    }

    let (result, output) = TASK.run_all_ports(&directory, "booking-window-inclusive-end");
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    let report = document(&output);
    for language in ["rust", "typescript", "semaprax-project"] {
        let record = result_for(
            &report,
            &format!("booking-window-inclusive-end::{language}"),
        );
        assert_eq!(record["public"]["passed"], true, "{language}: {record}");
        assert_eq!(record["hidden"]["passed"], false, "{language}: {record}");
        assert_eq!(record["leak_check"], "ok", "{language}: {record}");
        assert_eq!(record["status"], "failed", "{language}: {record}");
    }
}
