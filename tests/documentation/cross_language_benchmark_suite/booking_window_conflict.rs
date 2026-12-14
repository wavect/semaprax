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
    TASK.assert_correct("booking-window-correct");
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

    TASK.assert_hidden_failure(&directory, "booking-window-inclusive-end");
}
