//! Forged inputs for a match that joins an owned `string` beside arms that
//! return (#2990): what an arm yields, and the plan of the paths that leave.
use super::*;

const SOURCE: &str = r#"module test.replay_returning_arms;

@id("find")
fn find(c: i64) -> Option<i64> {
    if c > 3 { Option<i64>::Some { value: c } } else { Option<i64>::None {} }
}

@id("text")
fn text(c: i64) -> string {
    let held = string_concat("a", "b");
    match find(c) {
        Option::None {} => { return "none"; },
        Option::Some { value } => { if string_len(held) > value { "big" } else { "small" } },
    }
}

@id("main") fn main() -> i64 { string_len(text(1)) + string_len(text(9)) }
"#;

fn returning() -> (ResolvedProgram, ResolvedFunction) {
    let parsed = parse(SOURCE, Path::new("cleanup-replay-returning-arms.spx")).unwrap();
    let program = hir::resolve(&parsed).unwrap();
    let function = function(&program, "text");
    (program, function)
}

fn arms(function: &mut ResolvedFunction) -> &mut Vec<ResolvedMatchArm> {
    let ResolvedExprKind::Block { tail, .. } = &mut function.body.kind else {
        panic!("the body is a block")
    };
    let ResolvedExprKind::Match { arms, .. } = &mut tail.kind else {
        panic!("the body ends in a match")
    };
    arms
}

fn shape(program: &ResolvedProgram, function: &ResolvedFunction) -> Result<bool, Diagnostic> {
    let ResolvedExprKind::Block { tail, .. } = &function.body.kind else {
        panic!("the body is a block")
    };
    let ResolvedExprKind::Match {
        scrutinee, arms, ..
    } = &tail.kind
    else {
        panic!("the body ends in a match")
    };
    validate_match_skeleton_shape(program, function, tail, scrutinee, arms)
}

#[test]
fn a_match_beside_returning_arms_replays_and_its_forged_arms_do_not() {
    let (program, mut original) = returning();
    validate_structure(&program, &original).unwrap();
    shape(&program, &original).unwrap();
    assert_eq!(arms(&mut original)[0].value.ty, ResolvedType::Never);
    assert_eq!(arms(&mut original)[1].value.ty, ResolvedType::String);

    // No arm gives the value that the match claims.
    let mut forged = original.clone();
    arms(&mut forged)[1].value.ty = ResolvedType::Never;
    assert!(shape(&program, &forged).is_err());

    // The other arm neither gives a `string` nor leaves.
    for ty in [ResolvedType::I64, ResolvedType::Str, ResolvedType::Unit] {
        let mut forged = original.clone();
        arms(&mut forged)[0].value.ty = ty;
        assert!(shape(&program, &forged).is_err());
    }

    // An arm that gives a `string` without owning it.
    for ownership in [OwnershipMode::Value, OwnershipMode::Borrow] {
        let mut forged = original.clone();
        arms(&mut forged)[1].value.ownership = ownership;
        assert!(shape(&program, &forged).is_err());
    }

    let mut forged = original;
    arms(&mut forged).clear();
    assert!(shape(&program, &forged).is_err());
}

#[test]
fn the_plan_of_a_returning_arm_cannot_be_shortened() {
    let (program, original) = returning();
    let refused = |forged: &ResolvedFunction, what: &str| {
        let error = validate_structure(&program, forged).expect_err(what);
        assert_eq!(error.code, "SPX-H006", "{what}: {error:?}");
    };
    let mut returned = 0;
    let mut released = 0;
    for (index, exit) in original.cleanup_plan.exits.iter().enumerate() {
        if matches!(exit.continuation, ExitContinuation::FunctionReturn { .. }) {
            returned += 1;
            let mut forged = original.clone();
            forged.cleanup_plan.exits[index].continuation = ExitContinuation::ReturnUnit;
            refused(&forged, "a returned string became no value");
        }
        if !exit.finalize_in_order.is_empty() {
            released += 1;
            let mut forged = original.clone();
            forged.cleanup_plan.exits[index].finalize_in_order.clear();
            refused(&forged, "an exit kept its owners");
        }
    }
    assert!(returned > 0 && released > 0);
    for (index, block) in original.cleanup_plan.blocks.iter().enumerate() {
        if block.transitions.is_empty() {
            continue;
        }
        let mut forged = original.clone();
        forged.cleanup_plan.blocks[index].transitions.pop();
        refused(&forged, "a block lost its last ownership event");
    }
}
