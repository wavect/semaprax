//! Integration tests for the bounded SMT discharge engine: script
//! rendering, orchestration over [`super::solver::Verdict`], the
//! obligation-id collision this tranche's "Integration status" documents,
//! and (only under `--ignored`, with `SEMAPRAX_SMT_Z3_PATH` provisioned) a
//! real end-to-end run against Z3.
//!
//! Every `#[ignore]` test here follows
//! `tests/public_generic_native_adapter_v1/fixture.rs`'s existing pattern
//! for an externally provisioned tool: skipped by a bare `cargo test`,
//! run only by an operator who explicitly opts in with `--ignored` and has
//! set the provisioning environment variable named in the reason string.

use std::time::Duration;

use super::*;
use crate::assurance_manifest::{
    generate, obligation_id, AssuranceManifestOptions, ExternalRecords, Obligation, ObligationKind,
};
use crate::ast::Function;

fn function(source: &str) -> Function {
    let mut program = crate::parse(source, "smt-discharge-test.spx").expect("parse");
    program.functions.swap_remove(0)
}

#[test]
fn alpha_renamed_parameters_render_the_same_solver_script() {
    let left = function(
        "module app.t;\n@id(\"app.t.left\")\nfn left(a: i64) -> i64\n    ensures result == a\n{ let x = a + 1; x - 1 }\n",
    );
    let right = function(
        "module app.t;\n@id(\"app.t.right\")\nfn right(semaprax_smt_binding_1_1: i64) -> i64\n    ensures result == semaprax_smt_binding_1_1\n{ let renamed = semaprax_smt_binding_1_1 + 1; renamed - 1 }\n",
    );
    let left = render_postcondition_script(&translate_function(&left).unwrap(), 0, 2000);
    let right = render_postcondition_script(&translate_function(&right).unwrap(), 0, 2000);
    assert_eq!(left, right);
}

#[test]
fn domain_replay_accepts_only_solver_bindings_that_satisfy_requires() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(amount: i64) -> i64\n requires amount > 0\n ensures result == amount\n{ amount }\n",
    );
    let encoding = translate_function(&f).unwrap();
    let symbol = &encoding.parameter_symbols[0].symbol;
    let authored = Model::from([("amount".to_owned(), ModelValue::Int(7))]);
    let solver = |n| Model::from([(symbol.clone(), ModelValue::Int(n))]);
    assert_eq!(
        checked_domain_model(&f, &encoding, solver(7)).unwrap(),
        authored
    );
    assert_eq!(
        checked_domain_model(&f, &encoding, authored).unwrap_err(),
        "witness omits parameter `amount`"
    );
    assert_eq!(
        checked_domain_model(&f, &encoding, solver(0)).unwrap_err(),
        "requires[0] is false"
    );
}

#[test]
fn solver_model_symbols_replay_as_authored_parameter_names() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(semaprax_smt_binding_1_1: i64) -> i64\n    ensures result != semaprax_smt_binding_1_1\n{ semaprax_smt_binding_1_1 }\n",
    );
    let encoding = translate_function(&f).unwrap();
    let mut model = crate::assurance_manifest::smt_discharge::model::Model::new();
    model.insert(
        encoding.parameter_symbols[0].symbol.clone(),
        crate::assurance_manifest::smt_discharge::model::ModelValue::Int(7),
    );
    let model = replay_model_to_source(&encoding, model).unwrap();
    assert!(model.contains_key("semaprax_smt_binding_1_1"));
    assert!(matches!(
        replay_function(&f, &model),
        Ok(ReplayOutcome::EnsuresViolated { ensures_index: 0 })
    ));
}

/// Every executable module needs `fn main() -> i64`, exactly like
/// `assurance_manifest`'s own `write_temp` test helper appends; `generate()`
/// otherwise rejects the module before `derive_obligations` ever runs.
fn write_temp(source: &str, label: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "semaprax-smt-discharge-{label}-{}-{}.spx",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(
        &path,
        format!("{source}\n@id(\"app.t.smt_discharge_test_main\")\nfn main() -> i64 {{ 0 }}\n"),
    )
    .unwrap();
    path
}

fn short_limits() -> RunLimits {
    RunLimits {
        timeout: Duration::from_secs(5),
        max_output_bytes: 65_536,
    }
}

#[cfg(unix)]
fn fake_solver(label: &str, script: &str) -> (std::path::PathBuf, Provisioning) {
    use std::os::unix::fs::PermissionsExt;

    let path = std::env::temp_dir().join(format!(
        "semaprax-smt-public-version-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    (
        path.clone(),
        Provisioning {
            binary: path,
            identity: "z3",
        },
    )
}

#[cfg(unix)]
#[test]
fn public_solver_version_refuses_empty_nonzero_malformed_and_missing_fixtures() {
    for (label, script, expected) in [
        (
            "success",
            "printf 'Z3 version fixture\\n'",
            Some("Z3 version fixture"),
        ),
        ("empty", "exit 0", None),
        ("nonzero", "printf bad; exit 1", None),
        ("malformed", "printf '\\377'", None),
    ] {
        let (path, provisioning) = fake_solver(label, script);
        assert_eq!(solver_version(&provisioning).as_deref(), expected);
        std::fs::remove_file(path).unwrap();
    }
    assert_eq!(
        solver_version(&Provisioning {
            binary: std::path::PathBuf::from("/missing/semaprax-public-version"),
            identity: "z3",
        }),
        None
    );
}

#[cfg(unix)]
#[test]
fn proof_version_failure_is_inconclusive_and_timeout_skips_the_probe() {
    const PROBE: &str = "if [ \"$1\" = --version ]; then : > \"$0.attempt\"; exec sleep 30; fi";
    let (path, provisioning) = fake_solver(
        "broken-proof-version",
        &format!("{PROBE}\ncat >/dev/null\nprintf unsat"),
    );
    let attempt = path.with_extension("attempt");
    let f =
        function("module app.t; @id(\"app.t.f\") fn f(a: i64) -> i64 ensures result == a { a }");
    let outcome = discharge_postcondition(&f, 0, Some(&provisioning), &short_limits());
    assert!(
        matches!(outcome, DischargeOutcome::Inconclusive { reason } if reason.contains("version probe unavailable"))
    );
    assert!(attempt.is_file());
    std::fs::remove_file(attempt).unwrap();
    std::fs::remove_file(path).unwrap();

    let (path, provisioning) = fake_solver(
        "timeout-skips-version",
        &format!("{PROBE}\ncat >/dev/null\nprintf timeout"),
    );
    let outcome = discharge_postcondition(&f, 0, Some(&provisioning), &short_limits());
    assert!(
        matches!(outcome, DischargeOutcome::Inconclusive { reason } if reason.contains("bounded timeout"))
    );
    assert!(!path.with_extension("attempt").exists());
    std::fs::remove_file(path).unwrap();
}

#[cfg(unix)]
#[test]
fn unknown_query_does_not_wait_for_broken_version_probe() {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::temp_dir().join(format!(
        "semaprax-smt-version-integration-{}",
        std::process::id()
    ));
    std::fs::write(
        &path,
        "#!/bin/sh\nif [ \"$1\" = --version ]; then exec sleep 30; fi\ncat >/dev/null\nprintf 'unknown\\n'\n",
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    let provisioning = Provisioning {
        binary: path.clone(),
        identity: "z3",
    };
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64 ensures result == a { a }\n",
    );
    let start = std::time::Instant::now();
    let outcome = discharge_postcondition(
        &f,
        0,
        Some(&provisioning),
        &RunLimits {
            timeout: Duration::from_secs(2),
            max_output_bytes: 1024,
        },
    );
    assert!(
        matches!(outcome, DischargeOutcome::Inconclusive { ref reason } if reason.contains("unknown")),
        "{outcome:?}"
    );
    assert!(start.elapsed() < Duration::from_secs(3));
    std::fs::remove_file(path).unwrap();
}

// ---------------------------------------------------------------------
// Script rendering
// ---------------------------------------------------------------------

#[test]
fn postcondition_script_has_the_expected_shape() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a >= 0\n    ensures result >= 0\n{ a }\n",
    );
    let encoding = translate_function(&f).expect("supported");
    let script = render_postcondition_script(&encoding, 0, 2000);
    assert!(script.contains("(set-option :timeout 2000)"));
    assert!(script.contains("(set-logic QF_LIA)"));
    assert!(script.contains("(declare-const semaprax_smt_binding_0_0 Int)"));
    assert!(script.contains("(=> (>= semaprax_smt_binding_0_0 0) (>= semaprax_smt_binding_1_0 0))"));
    assert!(script.contains("(assert (not"));
    assert!(script.contains("(check-sat)"));
    assert!(script.contains("(get-model)"));
}

#[test]
fn a_derived_arithmetic_value_never_gets_an_unconditional_range_axiom() {
    // Regression for a real unsoundness this tranche's own development
    // found against a live Z3: at `a == i64::MAX`, `a + 1` overflows, so
    // if `result`'s declaration carried the same unconditional i64 range
    // axiom a genuine parameter gets, that axiom would directly contradict
    // `result`'s definitional equality to `a + 1` and make the whole query
    // vacuously (and wrongly) `unsat` — reporting a real overflow as
    // proved. `result`'s range must instead only ever appear as a guarded
    // *obligation* on the raw arithmetic term.
    let f = function(&format!(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a == {}\n    ensures result > a\n{{ a + 1 }}\n",
        i64::MAX
    ));
    let encoding = translate_function(&f).expect("supported");
    let script = render_postcondition_script(&encoding, 0, 2000);
    assert!(!script.contains("(and (>= semaprax_smt_binding_1_0"));
    assert!(script.contains("(assert (= semaprax_smt_binding_1_0 (+ semaprax_smt_binding_0_0 1)))"));
    assert!(script.contains("(>= (+ semaprax_smt_binding_0_0 1)"));
}

#[test]
fn the_same_function_renders_a_byte_identical_script_every_time() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a >= 0\n    ensures result >= 0\n{ a }\n",
    );
    let first = render_postcondition_script(&translate_function(&f).unwrap(), 0, 2000);
    let second = render_postcondition_script(&translate_function(&f).unwrap(), 0, 2000);
    assert_eq!(first, second);
}

#[test]
fn a_later_requires_cannot_justify_an_earlier_arithmetic_node() {
    let f = function(&format!(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a + 1 > a\n    requires a < {}\n    ensures result == a\n{{ a }}\n",
        i64::MAX
    ));
    let encoding = translate_function(&f).expect("supported");
    assert_eq!(encoding.requires_obligations.len(), 2);
    assert_eq!(encoding.requires_obligations[0].len(), 1);
    let script = render_postcondition_script(&encoding, 0, 2000);
    assert!(script.contains("(=> true (=> true (and (>= (+ semaprax_smt_binding_0_0 1)"));
    assert!(!script.contains(&format!(
        "(assert (< semaprax_smt_binding_0_0 {}))",
        i64::MAX
    )));
}

#[test]
fn variable_multiplication_cannot_claim_qf_lia() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64, b: i64) -> i64\n    ensures result == result\n{ a * b }\n",
    );
    assert!(matches!(
        translate_function(&f),
        Err(UnsupportedReason::NonlinearMultiplication)
    ));
}

#[test]
fn checked_reference_witness_distinguishes_overflow_and_empty_domain() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a + 1 > a\n    ensures result == a\n{ a }\n",
    );
    let witness = bounded_domain_witness(&f, 8).expect("zero is a witness");
    validate_domain_witness(&f, &witness).expect("checked replay");
    let overflow = Model::from([("a".to_owned(), ModelValue::Int(i64::MAX as i128))]);
    assert!(validate_domain_witness(&f, &overflow)
        .unwrap_err()
        .contains("trapped"));
    let contradictory = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a > 0\n    requires a < 0\n    ensures result == a\n{ a }\n",
    );
    assert!(bounded_domain_witness(&contradictory, 32).is_none());
}

/// A tiny independent checked-i64 oracle for model interpretation. This is
/// test evidence about the admitted examples, not a compiler proof.
#[test]
fn scalar_model_corpus_matches_checked_reference_execution() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a == 0 || a + 1 > 0\n    ensures result >= a\n{ if a == 0 { 0 } else { a + 1 } }\n",
    );
    for a in [i64::MIN, -2, -1, 0, 1, i64::MAX - 1, i64::MAX] {
        let model = Model::from([("a".to_owned(), ModelValue::Int(i128::from(a)))]);
        let actual = replay_function(&f, &model).expect("scalar model replays");
        let expected = if a == 0 {
            "valid"
        } else if let Some(next) = a.checked_add(1) {
            if next > 0 {
                "valid"
            } else {
                "requires_false"
            }
        } else {
            "trapped"
        };
        match (expected, &actual) {
            ("valid", ReplayOutcome::Inconsistent { detail }) => assert!(
                detail.contains("no trap or ensures violation"),
                "{a}: {detail}"
            ),
            ("requires_false", ReplayOutcome::Inconsistent { detail }) => {
                assert!(detail.contains("requires clause"), "{a}: {detail}")
            }
            ("trapped", ReplayOutcome::Trapped { .. }) => {}
            _ => panic!("model {a}: expected {expected}, got {actual:?}"),
        }
    }
}

// ---------------------------------------------------------------------
// Orchestration without a real solver process
// ---------------------------------------------------------------------

#[test]
fn discharge_is_inconclusive_with_a_closed_reason_when_no_solver_is_provisioned() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a >= 0\n    ensures result >= 0\n{ a }\n",
    );
    let outcome = discharge_postcondition(&f, 0, None, &short_limits());
    match outcome {
        DischargeOutcome::Inconclusive { reason } => assert!(reason.contains(ENV_Z3_PATH)),
        other => panic!("expected Inconclusive, got {other:?}"),
    }
}

#[test]
fn discharge_is_inconclusive_for_an_unsupported_function_without_touching_any_process() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64, b: i64) -> i64\n    ensures result >= 0\n{ a / b }\n",
    );
    let outcome = discharge_postcondition(&f, 0, None, &short_limits());
    match outcome {
        DischargeOutcome::Inconclusive { reason } => assert!(reason.contains("unsupported")),
        other => panic!("expected Inconclusive, got {other:?}"),
    }
}

#[test]
fn precondition_consistency_is_vacuous_with_no_requires_clauses() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    ensures result >= 0\n{ a }\n",
    );
    let outcome = discharge_precondition_consistency(&f, None, &short_limits());
    match outcome {
        DischargeOutcome::Inconclusive { reason } => assert!(reason.contains("vacuously")),
        other => panic!("expected Inconclusive, got {other:?}"),
    }
}

// ---------------------------------------------------------------------
// `to_method_record`: the closed mapping from outcome to assurance record
// ---------------------------------------------------------------------

#[test]
fn a_proved_outcome_becomes_an_smt_proved_method_record_with_a_proof_ref() {
    let outcome = DischargeOutcome::Proved {
        script_digest: "sha256:abc".to_owned(),
        solver_identity: "z3",
        solver_version: "Z3 version 4.13.0".to_owned(),
    };
    let record = to_method_record(&outcome, Duration::from_secs(2)).expect("a record");
    assert_eq!(
        record.class,
        crate::assurance_manifest::AssuranceClass::SmtProved
    );
    assert_eq!(record.tool, "z3");
    assert_eq!(record.proof_ref.as_deref(), Some("sha256:abc"));
}

#[test]
fn an_inconclusive_outcome_becomes_an_attempt_inconclusive_record_with_no_proof_ref() {
    let outcome = DischargeOutcome::Inconclusive {
        reason: "solver returned unknown".to_owned(),
    };
    let record = to_method_record(&outcome, Duration::from_secs(2)).expect("a record");
    assert_eq!(
        record.class,
        crate::assurance_manifest::AssuranceClass::AttemptInconclusive
    );
    assert_eq!(record.proof_ref, None);
    assert_eq!(record.detail.as_deref(), Some("solver returned unknown"));
}

#[test]
fn a_refuted_outcome_never_becomes_a_method_record() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    ensures result > a\n{ a }\n",
    );
    let model: Model = [("a".to_owned(), ModelValue::Int(5))].into_iter().collect();
    let replay = replay_function(&f, &model).unwrap();
    let outcome = DischargeOutcome::Refuted {
        replay,
        script_digest: "sha256:abc".to_owned(),
    };
    assert!(to_method_record(&outcome, Duration::from_secs(2)).is_none());
}

// ---------------------------------------------------------------------
// Obligation-id parity, and today's real integration gap (see the
// module doc's "Integration status"): an external SMT method record
// cannot yet be merged into the SAME obligation `derive_obligations`
// already populated with a `runtime_guarded` record. `generate()` fails
// closed with SPX-Z101 rather than silently dropping or overwriting
// either record.
// ---------------------------------------------------------------------

#[test]
fn postcondition_obligation_id_matches_derive_rs_locator_convention_exactly() {
    let expected = obligation_id(ObligationKind::Postcondition, "app.t.f", "ensure:0");
    assert_eq!(postcondition_obligation_id("app.t.f", 0), expected);
}

#[test]
fn merging_an_smt_method_into_an_already_derived_obligation_fails_closed_today() {
    let source = "module app.t;\n\n@id(\"app.t.check\")\nfn check(a: i64) -> i64\n    requires a >= 0\n    ensures result >= 0\n{ a }\n";
    let path = write_temp(source, "collision");

    // The plain generate() call already derives a `runtime_guarded`
    // postcondition obligation for `ensure:0`.
    let plain = generate(&path, &AssuranceManifestOptions::default());
    assert!(plain.is_ok(), "baseline generate() must succeed");

    // Attempting to attach this module's SmtProved finding to that exact
    // same obligation id, the only way `ExternalRecords` supports today,
    // collides rather than merges.
    let outcome = DischargeOutcome::Proved {
        script_digest: "sha256:deadbeef".to_owned(),
        solver_identity: "z3",
        solver_version: "Z3 version 4.13.0".to_owned(),
    };
    let method = to_method_record(&outcome, Duration::from_secs(2)).expect("a record");
    let external = ExternalRecords {
        obligations: vec![Obligation::new(
            ObligationKind::Postcondition,
            "app.t.check",
            "ensure:0",
        )
        .with_method(method)],
        assumptions: Vec::new(),
    };
    let options = AssuranceManifestOptions::default().with_external_records(external);
    let result = generate(&path, &options);
    std::fs::remove_file(&path).ok();

    let diagnostics = result.expect_err(
        "today, an external record sharing an already-derived obligation id fails closed \
         (SPX-Z101); see docs/SMT-DISCHARGE-V1.md \"Integration status\" for the follow-up \
         this documents rather than silently works around",
    );
    assert_eq!(diagnostics[0].code, "SPX-Z101");
    assert!(diagnostics[0]
        .message
        .contains("collided with an automatically derived obligation"));
}

// ---------------------------------------------------------------------
// Real end-to-end coverage against a provisioned Z3. Skipped by a bare
// `cargo test`; run explicitly with:
//   SEMAPRAX_SMT_Z3_PATH=/opt/homebrew/bin/z3 \
//     cargo test --locked -p semaprax --lib assurance_manifest::smt_discharge \
//     -- --ignored
// ---------------------------------------------------------------------

fn provisioned() -> Provisioning {
    provision_from_env().expect(
        "this test is #[ignore]d and must only be run with SEMAPRAX_SMT_Z3_PATH set to an \
         absolute path to a provisioned z3 binary",
    )
}

#[test]
#[ignore = "requires explicitly provisioned SEMAPRAX_SMT_Z3_PATH (z3)"]
fn provisioned_z3_proves_a_true_postcondition() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a >= 0\n    ensures result >= 0\n{ a }\n",
    );
    let provisioning = provisioned();
    let outcome = discharge_postcondition(&f, 0, Some(&provisioning), &short_limits());
    match outcome {
        DischargeOutcome::Proved {
            solver_identity,
            solver_version,
            ..
        } => {
            assert_eq!(solver_identity, "z3");
            assert_ne!(solver_version, "unrecorded");
        }
        other => panic!("expected Proved, got {other:?}"),
    }
}

#[test]
#[ignore = "requires explicitly provisioned SEMAPRAX_SMT_Z3_PATH (z3)"]
fn provisioned_z3_refutes_a_false_postcondition_with_a_validated_counterexample() {
    // `result > a` is false whenever the body just returns `a`; this must
    // never be provable, and any model the solver returns must replay as
    // a genuine `EnsuresViolated`.
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    ensures result > a\n{ a }\n",
    );
    let provisioning = provisioned();
    let outcome = discharge_postcondition(&f, 0, Some(&provisioning), &short_limits());
    match outcome {
        DischargeOutcome::Refuted { replay, .. } => {
            assert!(matches!(
                replay,
                ReplayOutcome::EnsuresViolated { ensures_index: 0 }
            ));
        }
        other => panic!("expected a validated Refuted counterexample, got {other:?}"),
    }
}

#[test]
#[ignore = "requires explicitly provisioned SEMAPRAX_SMT_Z3_PATH (z3)"]
fn provisioned_z3_refutes_an_overflow_at_the_exact_i64_extremum() {
    // Overflow boundary + exact extremum, as the issue's required test
    // list names explicitly: `a + 1` traps precisely when `a == i64::MAX`.
    let f = function(&format!(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a == {}\n    ensures result > a\n{{ a + 1 }}\n",
        i64::MAX
    ));
    let provisioning = provisioned();
    let outcome = discharge_postcondition(&f, 0, Some(&provisioning), &short_limits());
    match outcome {
        DischargeOutcome::Refuted { replay, .. } => {
            assert!(matches!(replay, ReplayOutcome::Trapped { .. }));
        }
        other => panic!("expected a validated Trapped counterexample, got {other:?}"),
    }
}

#[test]
#[ignore = "requires explicitly provisioned SEMAPRAX_SMT_Z3_PATH (z3)"]
fn provisioned_z3_reports_a_contradictory_precondition() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a > 0\n    requires a < 0\n    ensures result >= 0\n{ a }\n",
    );
    let provisioning = provisioned();
    let outcome = discharge_precondition_consistency(&f, Some(&provisioning), &short_limits());
    match outcome {
        DischargeOutcome::Inconclusive { reason } => assert!(reason.contains("contradictory")),
        other => panic!("expected a contradictory-precondition finding, got {other:?}"),
    }
    let outcome = discharge_postcondition(&f, 0, Some(&provisioning), &short_limits());
    match outcome {
        DischargeOutcome::Inconclusive { reason } => assert!(reason.contains("contradictory")),
        other => panic!("a contradictory requires must never prove a law: {other:?}"),
    }
    let encoding = translate_function(&f).unwrap();
    assert_eq!(
        check_domain(&f, &encoding, &provisioning, &short_limits()),
        DomainStatus::Contradictory
    );
}

#[test]
#[ignore = "requires explicitly provisioned SEMAPRAX_SMT_Z3_PATH (z3)"]
fn provisioned_z3_refutes_requires_overflow_before_a_later_filter() {
    let f = function(&format!(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a + 1 > a\n    requires a < {}\n    ensures result == a\n{{ a }}\n",
        i64::MAX
    ));
    let outcome = discharge_postcondition(&f, 0, Some(&provisioned()), &short_limits());
    assert!(
        matches!(
            outcome,
            DischargeOutcome::Refuted {
                replay: ReplayOutcome::Trapped { .. },
                ..
            }
        ),
        "{outcome:?}"
    );
}

#[test]
#[ignore = "requires explicitly provisioned SEMAPRAX_SMT_Z3_PATH (z3)"]
fn provisioned_z3_covers_every_admitted_numeric_type() {
    let provisioning = provisioned();
    let cases = [
        "module app.t;\n@id(\"app.t.i64\")\nfn i64_f(a: i64) -> i64\n    requires a >= 0\n    ensures result >= 0\n{ a }\n",
        "module app.t;\n@id(\"app.t.i32\")\nfn i32_f(a: i32) -> i32\n    requires a >= 0i32\n    ensures result >= 0i32\n{ a }\n",
        "module app.t;\n@id(\"app.t.u8\")\nfn u8_f(a: u8) -> u8\n    ensures result >= 0u8\n{ a }\n",
        "module app.t;\n@id(\"app.t.usize\")\nfn usize_f(a: usize) -> usize\n    ensures result >= 0usize\n{ a }\n",
        "module app.t;\n@id(\"app.t.bool\")\nfn bool_f(a: bool) -> bool\n    ensures result == a\n{ a }\n",
    ];
    for source in cases {
        let f = function(source);
        let outcome = discharge_postcondition(&f, 0, Some(&provisioning), &short_limits());
        assert!(
            matches!(outcome, DischargeOutcome::Proved { .. }),
            "{source}: expected Proved, got {outcome:?}"
        );
    }
}

#[test]
#[ignore = "requires explicitly provisioned SEMAPRAX_SMT_Z3_PATH (z3)"]
fn provisioned_z3_result_is_stable_across_repeated_runs_and_the_cache_key_is_reusable() {
    let f = function(
        "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a >= 0\n    ensures result >= 0\n{ a }\n",
    );
    let provisioning = provisioned();
    let encoding = translate_function(&f).unwrap();
    let script = render_postcondition_script(&encoding, 0, 5000);
    let key_input = CacheKeyInput {
        obligation_locator: "app.t.f:ensure:0",
        script: &script,
        solver_identity: provisioning.identity,
        solver_version: &solver_version(&provisioning).unwrap_or_else(|| "unrecorded".to_owned()),
        timeout: Duration::from_secs(5),
        assumption_ids: &[],
        target_policy: "none",
    };
    let key = cache_key(&key_input);

    let mut cache: DischargeCache<String> = DischargeCache::new();
    assert_eq!(cache.get(&key), None);
    let first = discharge_postcondition(&f, 0, Some(&provisioning), &short_limits());
    assert!(matches!(first, DischargeOutcome::Proved { .. }));
    cache.insert(key.clone(), "proved".to_owned());

    // A second run reuses the identical key; a real caller would skip the
    // solver call entirely on this hit.
    assert_eq!(cache.get(&key), Some("proved".to_owned()));
    let second = discharge_postcondition(&f, 0, Some(&provisioning), &short_limits());
    assert!(matches!(second, DischargeOutcome::Proved { .. }));
}

#[test]
#[ignore = "requires explicitly provisioned SEMAPRAX_SMT_Z3_PATH (z3)"]
fn provisioned_z3_handles_branch_sensitive_conditions() {
    let f = function(
        r#"
module app.t;
@id("app.t.f")
fn f(a: i64) -> i64
    ensures result >= 0
{ if a > 0 { a } else { 0 } }
"#,
    );
    let provisioning = provisioned();
    let outcome = discharge_postcondition(&f, 0, Some(&provisioning), &short_limits());
    assert!(matches!(outcome, DischargeOutcome::Proved { .. }));
}
