use crate::hir::{
    DeclarationId, ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedProgram,
};

const SOURCE: &str = r#"
module test.recursive_callback;
@id("r.inc") fn inc(value: i64) -> i64 { value + 1 }
@id("r.sum") fn sum(callback: fn(i64) -> i64, n: i64) -> i64 {
    if n <= 0 { 0 } else { callback(n) + sum(callback, n - 1) }
}
@id("app.main") fn main() -> i64 { sum(inc, 3) }
"#;

fn resolved() -> ResolvedProgram {
    crate::hir::resolve(&crate::check(SOURCE, "recursive-callback.spx").unwrap()).unwrap()
}

fn function<'a>(program: &'a mut ResolvedProgram, id: &str) -> &'a mut ResolvedFunction {
    program
        .functions
        .iter_mut()
        .find(|function| function.id.as_str() == id)
        .unwrap()
}

fn tail(mut expression: &mut ResolvedExpr) -> &mut ResolvedExpr {
    while matches!(expression.kind, ResolvedExprKind::Block { .. }) {
        let ResolvedExprKind::Block { tail, .. } = &mut expression.kind else {
            unreachable!()
        };
        expression = tail;
    }
    expression
}

fn self_arguments(program: &mut ResolvedProgram) -> &mut Vec<ResolvedExpr> {
    let ResolvedExprKind::If { else_branch, .. } =
        &mut tail(&mut function(program, "r.sum").body).kind
    else {
        panic!("guard")
    };
    let ResolvedExprKind::Binary { right, .. } = &mut tail(else_branch).kind else {
        panic!("sum")
    };
    let ResolvedExprKind::Call { args, .. } = &mut right.kind else {
        panic!("self call")
    };
    args
}

fn every_engine_refuses(program: &ResolvedProgram) {
    assert_eq!(crate::hir::validate(program).unwrap_err().code, "SPX-H006");
    assert!(crate::codegen::emit_hir_c(program).is_err());
    assert!(crate::wasm::emit_resolved_module(program).is_err());
}

#[test]
fn a_forged_target_is_refused_before_every_engine() {
    // A missing target, and the recursive helper itself as a target.
    for target in ["foreign.target", "r.sum"] {
        let mut forged = resolved();
        let ResolvedExprKind::Call { args, .. } =
            &mut tail(&mut function(&mut forged, "app.main").body).kind
        else {
            panic!("call")
        };
        args[0].kind = ResolvedExprKind::FunctionReference {
            target: DeclarationId::new(target),
        };
        every_engine_refuses(&forged);
        // The interpreter keeps its own check behind validation.
        let outcome =
            crate::interpreter::evaluate_resolved_zero_arg_i64(&forged, "app.main", 10_000);
        assert!(
            outcome.as_ref().map_or(true, |evaluated| matches!(
                evaluated.outcome,
                crate::interpreter::ResolvedEvaluationOutcome::GuardError(_)
            )),
            "{target}: {outcome:?}"
        );
    }
}

#[test]
fn a_forged_step_or_callback_loses_the_exception() {
    assert!(super::admits(function(&mut resolved(), "r.sum")));
    for step in [0, -1, i64::MIN] {
        let mut forged = resolved();
        let ResolvedExprKind::Binary { right, .. } = &mut self_arguments(&mut forged)[1].kind
        else {
            panic!("step")
        };
        right.kind = ResolvedExprKind::Int(step);
        assert!(!super::admits(function(&mut forged, "r.sum")), "{step}");
        every_engine_refuses(&forged);
    }
    let mut forged = resolved();
    self_arguments(&mut forged)[0].kind = ResolvedExprKind::FunctionReference {
        target: DeclarationId::new("r.inc"),
    };
    assert!(!super::admits(function(&mut forged, "r.sum")));
    every_engine_refuses(&forged);
}
