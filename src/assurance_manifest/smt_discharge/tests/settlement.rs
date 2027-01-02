//! Caller-level settlement regressions: a recognized first answer becomes
//! proof, contradiction, or counterexample evidence only when the whole
//! solver response settles cleanly. Every fixture answers `--version`, so a
//! refusal here can never be explained by the auxiliary version probe.

use super::*;

/// Answers the version probe, captures the query, records that it ran, and
/// sets `line` to the line holding the script's trailing command.
const PRELUDE: &str = r#"if [ "$1" = --version ]; then echo 'Z3 version fixture'; exit 0; fi
query=$(cat)
: > "$0.query"
line=$(printf '%s\n' "$query" | wc -l)"#;

/// Z3's response to the generated `(get-model)` after `unsat`.
const UNSAT_WITHOUT_MODEL: &str =
    r#"printf 'unsat\n(error "line %d column 10: model is not available")\n' "$line"; exit 1"#;

const TRUE_LAW: &str =
    "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    ensures result == a\n{ a }\n";
const FALSE_LAW: &str =
    "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    ensures result > a\n{ a }\n";
const GUARDED_LAW: &str = "module app.t;\n@id(\"app.t.f\")\nfn f(a: i64) -> i64\n    requires a >= 0\n    ensures result >= 0\n{ a }\n";

/// Run `body` as the solver for one `check`, and prove that the fixture
/// really received a query and has a working version probe.
fn with_solver<T>(label: &str, body: &str, check: impl FnOnce(&Provisioning) -> T) -> T {
    let (path, provisioning) = fake_solver(label, &format!("{PRELUDE}\n{body}"));
    let result = check(&provisioning);
    let queried = path.with_extension("query");
    assert!(queried.is_file(), "{label}: solver never received a query");
    assert_eq!(
        solver_version(&provisioning).as_deref(),
        Some("Z3 version fixture"),
        "{label}"
    );
    std::fs::remove_file(queried).unwrap();
    std::fs::remove_file(path).unwrap();
    result
}

fn discharge(label: &str, source: &str, body: &str) -> DischargeOutcome {
    with_solver(label, body, |provisioning| {
        discharge_postcondition(&function(source), 0, Some(provisioning), &short_limits())
    })
}

/// The refusal must also hold in the record a manifest caller would attach.
fn assert_no_evidence(label: &str, outcome: &DischargeOutcome) {
    assert!(
        matches!(outcome, DischargeOutcome::Inconclusive { .. }),
        "{label}: {outcome:?}"
    );
    let record = to_method_record(outcome, Duration::from_secs(5)).expect("an attempt record");
    assert_eq!(
        record.class,
        crate::assurance_manifest::AssuranceClass::AttemptInconclusive,
        "{label}"
    );
    assert_eq!(record.proof_ref, None, "{label}");
    assert!(record.runtime_fallback, "{label}");
}

/// A `sat` answer assigning `value` to the only parameter of `source`.
fn sat_answer(source: &str, value: i64) -> String {
    let encoding = translate_function(&function(source)).unwrap();
    let symbol = &encoding.parameter_symbols[0].symbol;
    format!(r"printf 'sat\n(\n  (define-fun {symbol} () Int {value})\n)\n'")
}

/// Answer the domain query with `domain` and the postcondition query, the
/// only one asserting a negated goal, with `postcondition`.
fn by_query(domain: &str, postcondition: &str) -> String {
    format!("case $query in\n*'(assert (not '*) {postcondition} ;;\n*) {domain} ;;\nesac")
}

#[test]
fn a_settled_unsat_response_is_a_proof() {
    for (label, body) in [
        ("settled-lone-unsat", r"printf 'unsat\n'"),
        ("settled-unsat-without-model", UNSAT_WITHOUT_MODEL),
    ] {
        let outcome = discharge(label, TRUE_LAW, body);
        assert!(
            matches!(outcome, DischargeOutcome::Proved { .. }),
            "{label}: {outcome:?}"
        );
        let record = to_method_record(&outcome, Duration::from_secs(5)).expect("a proof record");
        assert_eq!(
            record.class,
            crate::assurance_manifest::AssuranceClass::SmtProved
        );
        assert!(record.proof_ref.is_some());
        assert!(record.runtime_fallback);
    }
}

#[test]
fn an_unsettled_unsat_response_is_never_a_proof() {
    for (label, body) in [
        (
            "unsat-encoding-error",
            r#"printf 'unsat\n(error "line 3 column 9: unknown constant x")\n'; exit 1"#,
        ),
        (
            "unsat-encoding-error-exit-zero",
            r#"printf 'unsat\n(error "line 3 column 9: unknown constant x")\n'"#,
        ),
        (
            "encoding-error-before-unsat",
            r#"printf '(error "line 3 column 9: unknown constant x")\nunsat\n'; exit 1"#,
        ),
        (
            "unsat-extra-error-after-expected",
            r#"printf 'unsat\n(error "line %d column 10: model is not available")\n(error "late")\n' "$line"; exit 1"#,
        ),
        (
            "unsat-model-error-on-another-line",
            r#"printf 'unsat\n(error "line %d column 10: model is not available")\n' "$((line - 1))"; exit 1"#,
        ),
        (
            "unsat-model-error-exit-zero",
            r#"printf 'unsat\n(error "line %d column 10: model is not available")\n' "$line""#,
        ),
        ("unsat-failed-exit", r"printf 'unsat\n'; exit 1"),
        ("unsat-killed", r"printf 'unsat\n'; kill -9 $$"),
        ("unsat-second-answer", r"printf 'unsat\nsat\n'"),
        ("unsat-invalid-encoding", r"printf 'unsat\n\377'"),
        (
            "unsat-dirty-stderr",
            r"printf 'encoding failed\n' >&2; printf 'unsat\n'",
        ),
        (
            "unsat-without-model-dirty-stderr",
            r#"printf 'encoding failed\n' >&2
printf 'unsat\n(error "line %d column 10: model is not available")\n' "$line"; exit 1"#,
        ),
    ] {
        assert_no_evidence(label, &discharge(label, TRUE_LAW, body));
    }
}

#[test]
fn only_a_settled_sat_response_is_a_counterexample() {
    let sat = sat_answer(FALSE_LAW, 5);
    let outcome = discharge("settled-sat", FALSE_LAW, &sat);
    assert!(
        matches!(
            outcome,
            DischargeOutcome::Refuted {
                replay: ReplayOutcome::EnsuresViolated { ensures_index: 0 },
                ..
            }
        ),
        "{outcome:?}"
    );

    for (label, body) in [
        ("sat-wrong-sort", sat.replace("Int 5", "Bool true")),
        (
            "sat-quoted-wrong-sort",
            sat.replace("define-fun ", "define-fun |")
                .replace(" () Int 5", "| () Bool true"),
        ),
        ("sat-inconsistent-sort", sat.replace("Int 5", "Bool 5")),
        (
            "sat-out-of-range",
            sat.replace("Int 5", "Int 9223372036854775808"),
        ),
        ("sat-failed-exit", format!("{sat}; exit 1")),
        (
            "sat-dirty-stderr",
            format!("printf 'encoding failed\\n' >&2; {sat}"),
        ),
        (
            "sat-encoding-error",
            format!("{sat}; printf '(error \"late\")\\n'; exit 1"),
        ),
        ("sat-second-model", format!("{sat}; {sat}")),
        ("sat-invalid-encoding", format!("{sat}; printf '\\377'")),
    ] {
        assert_no_evidence(label, &discharge(label, FALSE_LAW, &body));
    }
}

#[test]
fn a_proof_needs_a_settled_domain_witness() {
    let witness = sat_answer(GUARDED_LAW, 7);
    let outcome = discharge(
        "domain-settled",
        GUARDED_LAW,
        &by_query(&witness, UNSAT_WITHOUT_MODEL),
    );
    assert!(
        matches!(outcome, DischargeOutcome::Proved { .. }),
        "{outcome:?}"
    );

    for (label, domain) in [
        ("domain-failed-exit", format!("{witness}; exit 1")),
        (
            "domain-dirty-stderr",
            format!("printf 'encoding failed\\n' >&2; {witness}"),
        ),
    ] {
        let body = by_query(&domain, UNSAT_WITHOUT_MODEL);
        assert_no_evidence(label, &discharge(label, GUARDED_LAW, &body));
    }
}

#[test]
fn an_unsettled_unsat_response_is_never_a_contradictory_precondition() {
    let f = function(GUARDED_LAW);
    let encoding = translate_function(&f).unwrap();
    let domain = |label: &str, body: &str| {
        with_solver(label, body, |provisioning| {
            check_domain(&f, &encoding, provisioning, &short_limits())
        })
    };
    let consistency = |label: &str, body: &str| {
        let outcome = with_solver(label, body, |provisioning| {
            discharge_precondition_consistency(&f, Some(provisioning), &short_limits())
        });
        match outcome {
            DischargeOutcome::Inconclusive { reason } => reason,
            other => panic!("{label}: {other:?}"),
        }
    };

    assert_eq!(
        domain("contradiction-domain", UNSAT_WITHOUT_MODEL),
        DomainStatus::Contradictory
    );
    assert!(consistency("contradiction-lone", r"printf 'unsat\n'").contains("contradictory"));
    // Consistency now requests a witness just like the proof path. The
    // transport separately rejects this error for check-sat-only scripts.
    assert!(consistency("contradiction-with-model", UNSAT_WITHOUT_MODEL).contains("contradictory"));

    for (label, body) in [
        ("contradiction-failed-exit", r"printf 'unsat\n'; exit 1"),
        (
            "contradiction-dirty-stderr",
            r"printf 'encoding failed\n' >&2; printf 'unsat\n'",
        ),
        (
            "contradiction-encoding-error",
            r#"printf 'unsat\n(error "line 3 column 9: unknown constant x")\n'; exit 1"#,
        ),
    ] {
        let status = domain(label, body);
        assert!(
            matches!(status, DomainStatus::Unknown { .. }),
            "{label}: {status:?}"
        );
        let reason = consistency(label, body);
        assert!(!reason.contains("contradictory"), "{label}: {reason}");
    }
}
