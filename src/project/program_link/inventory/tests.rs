//! Checked HIR cannot be forged from source, so these cases edit it directly.
use super::*;
use crate::hir::{self, DeclarationId, ResolvedExpr};

const SOURCE: &str = r#"
module test.joined_flow;
@id("jf.inc") fn inc(value: i64) -> i64 { value + 1 }
@id("jf.dec") fn dec(value: i64) -> i64 { value - 1 }
@id("jf.even") fn even(value: i64) -> bool { value % 2 == 0 }
@id("jf.each") fn each<T>(values: own Vec<T>, callback: fn(T) -> T) -> Vec<T> {
    let mut output = vec_with_capacity<T>(1usize);
    output = vec_push<T>(output, callback(values[0usize]));
    output
}
@id("jf.choose") fn choose(flag: bool) -> fn(i64) -> i64 {
    if flag { inc } else { dec }
}
@id("jf.main") fn main() -> i64 {
    let chosen = choose(even(2));
    let values = vec_push<i64>(vec_with_capacity<i64>(1usize), 1);
    let result = each<i64>(values, chosen);
    result[0usize]
}
"#;

fn resolved() -> ResolvedProgram {
    let program = crate::check(SOURCE, "joined-flow.spx").unwrap();
    hir::resolve(&program).unwrap()
}

fn analyze(program: &ResolvedProgram) -> Result<Found, Error> {
    let mut found = Found::default();
    walk(program, ["jf.main".to_owned()], false, &mut found)?;
    Ok(found)
}

/// The function reference in the first branch of `choose`.
fn selected(program: &mut ResolvedProgram) -> &mut DeclarationId {
    fn first(expr: &mut ResolvedExpr) -> &mut DeclarationId {
        match &mut expr.kind {
            ResolvedExprKind::Block { tail, .. } => first(tail),
            ResolvedExprKind::If { then_branch, .. } => first(then_branch),
            ResolvedExprKind::FunctionReference { target } => target,
            other => panic!("unexpected selector body: {other:?}"),
        }
    }
    let choose = program
        .functions
        .iter_mut()
        .find(|function| function.id.as_str() == "jf.choose")
        .unwrap();
    first(&mut choose.body)
}

#[test]
fn a_selector_gives_only_its_own_targets() {
    let found = analyze(&resolved()).unwrap();
    assert!(found.unresolved.is_empty());
    let row = found.rows.values().next().unwrap();
    assert_eq!(found.rows.len(), 1);
    let flows: Vec<_> = row
        .callbacks
        .iter()
        .map(|(_, bindings)| (bindings[0].1.target.clone(), bindings[0].1.resolution()))
        .collect();
    assert_eq!(
        flows,
        [
            (Target::Function("jf.dec".to_owned()), "possible"),
            (Target::Function("jf.inc".to_owned()), "possible"),
        ]
    );
}

#[test]
fn forged_targets_and_instances_are_refused() {
    // A name that is not declared, and one whose signature does not fit.
    for forged in ["jf.forged", "jf.even"] {
        let mut program = resolved();
        *selected(&mut program) = DeclarationId::new(forged);
        let errors = analyze(&program).err().expect("forged target");
        assert_eq!(errors[0].code, "SPX-G227", "{forged}");
    }
    let mut program = resolved();
    program.function_instances[0].template = DeclarationId::new("jf.forged");
    let errors = analyze(&program).err().expect("forged instance");
    assert_eq!(errors[0].code, "SPX-G227");
}
