use super::*;

const SATISFIABLE: &str = "requires is satisfiable";

fn nonnegative() -> Function {
    function(
        "module app.t; @id(\"app.t.f\") fn f(a: i64) -> i64 requires a >= 0 ensures result == a { a }",
    )
}

fn reason(f: &Function, solver: &Provisioning) -> String {
    match discharge_precondition_consistency(f, Some(solver), &short_limits()) {
        DischargeOutcome::Inconclusive { reason } => reason,
        other => panic!("expected a consistency diagnostic, got {other:?}"),
    }
}

#[test]
#[ignore = "requires explicitly provisioned SEMAPRAX_SMT_Z3_PATH (z3)"]
fn provisioned_z3_reports_a_satisfiable_precondition() {
    let diagnostic = reason(&nonnegative(), &provisioned());
    assert!(diagnostic.contains(SATISFIABLE), "{diagnostic}");
}

#[test]
fn consistency_requires_a_checked_domain_witness() {
    let f = nonnegative();
    let encoding = translate_function(&f).unwrap();
    let symbol = &encoding.parameter_symbols[0].symbol;
    let model = |value: &str| format!("sat\n((define-fun {symbol} () Int {value}))");
    for (output, expected) in [
        (model("0"), SATISFIABLE),
        ("sat".to_owned(), "malformed solver output"),
        ("sat\n(".to_owned(), "malformed solver output"),
        ("sat\n()".to_owned(), "omits parameter"),
        (model("(- 1)"), "requires[0] is false"),
        (model("9223372036854775808"), "outside its sort/range"),
        (
            format!("{}\n(error \"unexpected\")", model("0")),
            "malformed solver output",
        ),
    ] {
        let (path, solver) = fake_solver(
            "consistency",
            &format!("cat >/dev/null\nprintf '%s' '{output}'"),
        );
        let diagnostic = reason(&f, &solver);
        std::fs::remove_file(path).unwrap();
        assert!(diagnostic.contains(expected), "{output}: {diagnostic}");
        assert_eq!(diagnostic.contains(SATISFIABLE), expected == SATISFIABLE);
    }
}

#[test]
fn no_requires_stays_vacuous_even_with_a_provisioned_solver() {
    let f =
        function("module app.t; @id(\"app.t.f\") fn f(a: i64) -> i64 ensures result == a { a }");
    let (path, solver) = fake_solver("vacuous", "cat >/dev/null\nprintf unsat");
    let diagnostic = reason(&f, &solver);
    std::fs::remove_file(path).unwrap();
    assert!(diagnostic.contains("vacuously satisfiable"), "{diagnostic}");
}
