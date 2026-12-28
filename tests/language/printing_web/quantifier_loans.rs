//! #3120: only a quantifier generated for this postcondition may borrow the result.
use semaprax::{check, hir, parse};

fn predicate(name: &str, id: &str) -> String {
    format!(
        r#"module m;
@id("{id}") fn {name}(xs: borrow Vec<i64>) -> bool {{ true }}
@id("m.make") fn make() -> Vec<i64>
    ensures {name}(result)
{{ vec_with_capacity<i64>(1usize) }}
@id("m.main") fn main() -> i64 {{ 0 }}
"#
    )
}

#[test]
fn authored_predicates_cannot_borrow_the_provisional_vector_by_name() {
    for name in [
        "inspect",
        "forall_1",
        "exists_1",
        "forall_1_at",
        "exists_1_at",
    ] {
        let source = predicate(name, "m.keep");
        // The same predicate can still read an ordinary named carrier.
        let ordinary = source
            .replace(&format!("{name}(result)"), "vec_len<i64>(result) == 0usize")
            .replace(
                "{ 0 }",
                &format!("{{ let xs = make(); if {name}(xs) {{ 0 }} else {{ 1 }} }}"),
            );
        check(&ordinary, "ordinary.spx").unwrap();
        let diagnostics = check(&source, "predicate.spx").unwrap_err();
        let errors = diagnostics
            .iter()
            .filter(|d| d.severity.is_error())
            .collect::<Vec<_>>();
        assert_eq!(errors.len(), 1, "{name}: {diagnostics:?}");
        assert_eq!(errors[0].code, "SPX-O118", "{name}: {diagnostics:?}");
        let span = errors[0].span.unwrap();
        assert_eq!(&source[span.start..span.end], "result");
    }
}

#[test]
fn an_explicit_id_cannot_claim_a_generated_result_loan() {
    let source = predicate("forall_1", "quantifier:ensures:m.make#forall_1");
    assert_eq!(
        parse(&source, "impersonation.spx").unwrap_err().code,
        "SPX-P103"
    );
}

#[test]
fn a_result_loan_cannot_be_redirected_to_another_owners_quantifier() {
    let source = r#"module m;
@id("m.first") fn first() -> Vec<i64>
    ensures forall x in result: x >= 0
{ vec_with_capacity<i64>(1usize) }
@id("m.second") fn second() -> Vec<i64>
    ensures forall x in result: x >= 0
{ vec_with_capacity<i64>(1usize) }
@id("m.main") fn main() -> i64 { 0 }
"#;
    let program = check(source, "owners.spx").unwrap();
    let mut resolved = hir::resolve(&program).unwrap();
    hir::validate(&resolved).unwrap();

    // Both checks have the same signature, effects and borrow modes.
    let other = resolved
        .functions
        .iter()
        .find(|f| f.id.as_str() == "m.second")
        .unwrap();
    let hir::ResolvedExprKind::Call { callee, .. } = &other.ensures[0].kind else {
        panic!("expected a quantifier call")
    };
    let replacement = callee.clone();
    let first = resolved
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "m.first")
        .unwrap();
    let hir::ResolvedExprKind::Call { callee, .. } = &mut first.ensures[0].kind else {
        panic!("expected a quantifier call")
    };
    assert_ne!(*callee, replacement);
    *callee = replacement;
    let diagnostic = hir::validate(&resolved).unwrap_err();
    assert_eq!(diagnostic.code, "SPX-H006");
    assert!(
        diagnostic.message.contains("provisional Copy Vec result"),
        "{diagnostic:?}"
    );
}
