//! A match on a variant that joins a `string` beside a returning arm: the
//! replay admits the honest plan and refuses each forged one.
use semaprax::{
    cleanup_plan::{
        BlockId, CleanupPlace, CleanupPlan, CleanupTransition, ExitContinuation, StorageId,
    },
    hir::{self, ExpressionId, ResolvedExpr, ResolvedExprKind, ResolvedProgram, ResolvedType},
};

const SOURCE: &str = r#"module test.leaving_arm;
@id("pick") fn pick(n: i64) -> Option<i64> {
    if n > 3 { Option<i64>::Some { value: n } } else { Option<i64>::None {} }
}
@id("word") fn word(n: i64) -> string {
    let kept = string_concat("k", "e");
    match pick(n) {
        Option::Some { value } => string_concat("v", "w"),
        Option::None {} => { return string_concat("no", "ne"); },
    }
}
@id("main") fn main() -> i64 { let text = word(1); string_len(text) }
"#;

/// The join of `word` and the value of its arm that yields.
struct Sites {
    join: ExpressionId,
    yields: ExpressionId,
}

fn resolved() -> ResolvedProgram {
    let ast = semaprax::check(SOURCE, "leaving-arm.spx").unwrap();
    let program = hir::resolve(&ast).unwrap();
    hir::validate(&program).expect("the honest plan replays");
    program
}

fn word(program: &mut ResolvedProgram) -> &mut hir::ResolvedFunction {
    program
        .functions
        .iter_mut()
        .find(|function| function.name == "word")
        .unwrap()
}

fn join(body: &mut ResolvedExpr) -> &mut ResolvedExpr {
    let ResolvedExprKind::Block { tail, .. } = &mut body.kind else {
        panic!("function body");
    };
    tail
}

fn arm(join: &mut ResolvedExpr, index: usize) -> &mut ResolvedExpr {
    let ResolvedExprKind::Match { arms, .. } = &mut join.kind else {
        panic!("the match is the tail");
    };
    assert_eq!(arms.len(), 2);
    &mut arms[index].value
}

fn temporary(expression: &ExpressionId) -> StorageId {
    StorageId::Temporary(expression.clone())
}

/// The block and index of the only transfer into `storage` that `from` admits.
fn transfer(
    plan: &CleanupPlan,
    storage: &StorageId,
    from: impl Fn(&CleanupPlace) -> bool,
) -> (usize, usize) {
    let mut found = Vec::new();
    for (block, item) in plan.blocks.iter().enumerate() {
        for (index, transition) in item.transitions.iter().enumerate() {
            if let CleanupTransition::Transfer {
                source,
                destination,
                ..
            } = transition
            {
                if &destination.storage == storage && from(source) {
                    found.push((block, index));
                }
            }
        }
    }
    assert_eq!(found.len(), 1, "{found:?}");
    found[0]
}

/// The transfer of the returned value, which does not come from the body.
fn returned(plan: &CleanupPlan, body: &ExpressionId) -> (usize, usize) {
    transfer(plan, &StorageId::ProvisionalResult, |source| {
        source.storage != temporary(body)
    })
}

/// The exit that settles `kept` after the return.
fn settled(plan: &CleanupPlan) -> usize {
    let control = plan.lexical_control.as_ref().unwrap();
    assert_eq!(control.exits.len(), 1, "one return");
    let resume = control.exits[0].resume.unwrap();
    let exit = plan
        .exits
        .iter()
        .position(|exit| exit.from == resume)
        .unwrap();
    assert_eq!(plan.exits[exit].finalize_in_order.len(), 1, "only `kept`");
    exit
}

#[test]
fn a_forged_plan_of_a_leaving_arm_is_refused() {
    type Forge = fn(&mut CleanupPlan, &Sites, &ExpressionId);
    let forgeries: [(&str, Forge); 6] = [
        ("the join gets no value", |plan, sites, _| {
            let (block, index) = transfer(plan, &temporary(&sites.join), |source| {
                source.storage == temporary(&sites.yields)
            });
            plan.blocks[block].transitions.remove(index);
        }),
        ("the returned value enters the join", |plan, sites, body| {
            let (block, index) = returned(plan, body);
            let CleanupTransition::Transfer { destination, .. } =
                &mut plan.blocks[block].transitions[index]
            else {
                unreachable!()
            };
            destination.storage = temporary(&sites.join);
        }),
        ("the return has no result", |plan, _, body| {
            let (block, index) = returned(plan, body);
            plan.blocks[block].transitions.remove(index);
        }),
        ("the return continues at the join", |plan, sites, body| {
            let (block, _) = transfer(plan, &temporary(body), |source| {
                source.storage == temporary(&sites.join)
            });
            let edge = plan
                .exits
                .iter()
                .find_map(|exit| match &exit.continuation {
                    ExitContinuation::FunctionReturn { edge, .. } => Some(*edge),
                    _ => None,
                })
                .unwrap();
            let target: BlockId = plan.blocks[block].id;
            plan.edges[edge.0 as usize].to = target;
        }),
        ("the return leaks a live owner", |plan, _, _| {
            let exit = settled(plan);
            plan.exits[exit].finalize_in_order.clear();
        }),
        ("the return drops an owner twice", |plan, _, _| {
            let exit = settled(plan);
            let again = plan.exits[exit].finalize_in_order[0].clone();
            plan.exits[exit].finalize_in_order.push(again);
        }),
    ];
    let honest = resolved();
    for (label, forge) in forgeries {
        let mut hostile = honest.clone();
        let function = word(&mut hostile);
        let body = function.body.id.clone();
        let join = join(&mut function.body);
        let sites = Sites {
            join: join.id.clone(),
            yields: arm(join, 0).id.clone(),
        };
        forge(&mut function.cleanup_plan, &sites, &body);
        let failure = hir::validate(&hostile).expect_err(label);
        assert_eq!(failure.code, "SPX-H006", "{label}: {}", failure.message);
    }
}

/// The terminal type is what lets an arm beside the join yield nothing. It
/// cannot be put on an arm that gives a value or taken from one that leaves.
#[test]
fn a_forged_type_of_an_arm_is_refused() {
    for (index, ty) in [
        (0, ResolvedType::Never),
        (1, ResolvedType::String),
        (1, ResolvedType::I64),
    ] {
        let mut hostile = resolved();
        let value = arm(join(&mut word(&mut hostile).body), index);
        assert_ne!(value.ty, ty);
        value.ty = ty.clone();
        let failure = hir::validate(&hostile).expect_err("a forged arm type");
        assert_eq!(failure.code, "SPX-H006", "{index} {ty:?}");
    }
}
