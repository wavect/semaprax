use super::*;
fn primary() -> Diagnostic {
    Diagnostic::io_static("SPX-M104", "invalid or duplicate pattern binding `value`")
}
#[test]
fn optional_help_pays_exact_backing_and_preserves_primary() {
    let original = primary();
    let length = authoring_repair_help(original.code, &original.message)
        .unwrap()
        .len();
    let (found, overflow, used) = crate::bounded_output::with_limit_usage(length, || {
        with_authoring_repair_help(original.clone())
    });
    assert!(!overflow);
    assert_eq!(used, length);
    assert_eq!(found.help.as_ref().unwrap().capacity(), length);
    let mut stripped = found;
    stripped.help = None;
    assert_eq!(stripped, original);
}
#[test]
fn short_zero_and_reserved_floor_keep_the_primary_without_refusal() {
    let length = authoring_repair_help(primary().code, &primary().message)
        .unwrap()
        .len();
    for limit in [0, length - 1, length] {
        let (found, overflow, used, refusal) =
            crate::bounded_output::with_limit_usage_refusal(limit, || {
                if limit == length {
                    assert!(crate::bounded_output::set_active_floor(1));
                }
                with_authoring_repair_help(primary())
            });
        assert_eq!(found, primary());
        assert!(!overflow);
        assert_eq!(used, 0);
        assert_eq!(refusal, None);
    }
}
#[test]
fn sticky_refusal_and_existing_help_remain_authoritative() {
    let (found, overflow, used, refusal) =
        crate::bounded_output::with_limit_usage_refusal(4096, || {
            assert!(!crate::bounded_output::reserve_active_required(4097));
            with_authoring_repair_help(primary())
        });
    assert_eq!(found, primary());
    assert!(overflow);
    assert_eq!(used, 0);
    assert_eq!(refusal.unwrap().requested, 4097);
    let original = primary().with_help("existing authoritative help");
    assert_eq!(with_authoring_repair_help(original.clone()), original);
}
#[test]
fn reasons_do_not_decorate_unrelated_fields_or_transcript_errors() {
    assert!(authoring_repair_help("SPX-M104", "unknown or duplicate pattern field `x`").is_none());
    assert!(authoring_repair_help("SPX-T269", "stdout_write expects Slice<u8>").is_none());
    for message in [
        "stdout_write path reaches 2 sites; limit is 1",
        "stderr_write path reaches 2 sites; limit is 1",
        "transcript output is reachable from a while condition",
        "a while body may contain only runtime-bounded append output",
        "transcript-write executable closure is cyclic",
    ] {
        assert!(authoring_repair_help("SPX-T269", message).is_some());
    }
}

#[test]
fn publication_witness_keeps_exact_repair_and_primary_at_optional_limits() {
    use crate::bounded_output::{set_active_floor, with_limit_usage_refusal};
    let mut original = with_authoring_repair_help(Diagnostic::io_static(
        "SPX-T269",
        "stdout_write path reaches 2 sites; limit is 1",
    ));
    original.path = Some("publication.spx".to_owned());
    original.span = Some(crate::ast::Span {
        start: 7,
        end: 13,
        line: 2,
        column: 3,
    });
    let witness = "call path: app.main -> app.write; first and second stdout sites";
    let expected = format!("{witness}\n\n{}", original.help.as_deref().unwrap());
    let controls = capacity_witness_receiving_bytes();
    let exact = controls + expected.len();
    assert!(controls > 0 && expected.len() > 1);
    for (limit, floor) in [
        (0, 0),
        (controls - 1, 0),
        (controls, 0),
        (exact - 1, 0),
        (exact, 0),
        (controls, 1),
        (exact, 1),
    ] {
        let input = original.clone();
        let proof = witness.to_owned();
        let (actual, refused, used, first) = with_limit_usage_refusal(limit, || {
            assert!(set_active_floor(floor));
            with_capacity_witness(input, proof)
        });
        assert!(!refused && first.is_none());
        eprintln!("capacity_witness controls={controls} backing={} limit={limit} floor={floor} used={used}", expected.len());
        if limit == exact && floor == 0 {
            assert_eq!(used, exact);
            assert_eq!(actual, original.clone().with_help(&expected));
            assert_eq!(actual.help.as_ref().unwrap().capacity(), expected.len());
            assert!(actual.help.as_deref().unwrap().starts_with(witness));
        } else {
            // Paid control work is not refunded when optional backing is short.
            assert_eq!(
                used,
                if limit - floor >= controls {
                    controls
                } else {
                    0
                }
            );
            assert_eq!(actual, original.clone().with_help(witness));
        }
    }
}

#[test]
fn publication_witness_never_replaces_a_sticky_refusal_or_invents_a_repair() {
    use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
    let original = with_authoring_repair_help(Diagnostic::io_static(
        "SPX-T269",
        "stderr_write path reaches 2 sites; limit is 1",
    ));
    let expected = original.clone().with_help("original witness");
    let witness = "original witness".to_owned();
    let (actual, refused, used, first) = with_limit_usage_refusal(0, || {
        assert!(!reserve_active_required(1));
        with_capacity_witness(original, witness)
    });
    assert!(refused);
    assert_eq!(used, 0);
    assert_eq!(first.unwrap().requested, 1);
    assert_eq!(actual, expected);
    let unrelated = Diagnostic::io_static("SPX-T269", "stdout_write expects Slice<u8>")
        .with_help("existing unrelated help");
    assert_eq!(
        with_capacity_witness(unrelated.clone(), "witness".to_owned()),
        unrelated.with_help("witness")
    );
    // An absent repair and an explicit empty repair remain distinct inputs;
    // both preserve the old complete Some("") witness fallback.
    for help in [None, Some(String::new())] {
        let mut original =
            Diagnostic::io_static("SPX-T269", "stdout_write path reaches 2 sites; limit is 1");
        original.help = help;
        let expected = original.clone().with_help(String::new());
        let (actual, refused, used, first) =
            with_limit_usage_refusal(capacity_witness_receiving_bytes(), || {
                with_capacity_witness(original, String::new())
            });
        assert_eq!(actual, expected);
        assert_eq!(actual.help.as_deref(), Some(""));
        assert_eq!(used, capacity_witness_receiving_bytes());
        assert!(!refused && first.is_none());
    }
}

#[test]
fn publication_composition_pays_all_backing_and_complete_drop() {
    use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
    use crate::test_allocation_observer::measure;
    let (((), allocation), refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
        measure(|| {
            let diagnostic = with_authoring_repair_help(Diagnostic::io_static(
                "SPX-T269",
                "stdout_write path reaches 2 sites; limit is 1",
            ));
            let witness = "original causal witness";
            assert!(reserve_active_required(witness.len()));
            let diagnostic = with_capacity_witness(diagnostic, witness.to_owned());
            assert!(diagnostic.help.as_deref().unwrap().starts_with(witness));
            assert!(diagnostic
                .help
                .as_deref()
                .unwrap()
                .contains("publish once per stream"));
            drop(diagnostic);
        })
    });
    assert!(!refused && first.is_none());
    assert!(!allocation.invalid && allocation.live == 0);
    assert_eq!(allocation.allocated, allocation.freed);
    assert!(allocation.allocated <= paid);
    // Input ownership and every partial Drop are inside this second probe.
    let controls = capacity_witness_receiving_bytes();
    let (((), allocation), refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
        measure(|| {
            let diagnostic = with_authoring_repair_help(Diagnostic::io_static(
                "SPX-T269",
                "stdout_write path reaches 2 sites; limit is 1",
            ));
            let witness = "original causal witness";
            assert!(reserve_active_required(witness.len()));
            let witness = witness.to_owned();
            // A floor leaves room only for the real control bank. No String
            // backing is acquired, and the complete old witness is retained.
            let remaining = crate::bounded_output::active_remaining().unwrap();
            assert!(crate::bounded_output::set_active_floor(
                remaining - controls
            ));
            let diagnostic = with_capacity_witness(diagnostic, witness);
            assert_eq!(diagnostic.code, "SPX-T269");
            assert_eq!(diagnostic.help.as_deref(), Some("original causal witness"));
            drop(diagnostic);
        })
    });
    assert!(!refused && first.is_none());
    assert!(!allocation.invalid && allocation.live == 0);
    assert_eq!(allocation.allocated, allocation.freed);
    assert!(allocation.allocated <= paid);
    complete_capacity_witness_source_custody();
}

fn complete_capacity_witness_source_custody() {
    let helpers = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/docs/evidence/capacity-witness-controls-851-next-20261016/helpers.before.rs.txt"
    ));
    let tests = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/docs/evidence/capacity-witness-controls-851-next-20261016/three-tests.before.rs.txt"
    ));
    let expected = format!("//! Complete Main8fb capacity-witness receiver and all three original controls.\nuse super::*;\n\n{helpers}\n#[cfg(test)]\nmod tests {{\n    use super::*;\n\n{tests}\n}}\n");
    assert_eq!(include_str!("before_capacity_witness.rs"), expected);
    let receiving = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/docs/evidence/capacity-witness-controls-851-next-20261016/helpers.after.rs.txt"
    ));
    assert_eq!(include_str!("../hints.rs").matches(receiving).count(), 1);
}
