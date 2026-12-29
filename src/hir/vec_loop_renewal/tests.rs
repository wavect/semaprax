//! Existing owned payloads retain the vector cell's exact cleanup history.
use super::*;
use crate::cleanup_plan::CleanupTransition;

const SOURCE: &str = r#"module owned_loop;
@id("row") record Row { @id("row.text") text:string, @id("row.n") n:i64, }
@id("main") fn main()->i64 {
 let mut words=vec_with_capacity<string>(2usize);
 let mut rows=vec_with_capacity<Row>(2usize);
 let mut i=0;
 while i<2 {
  if i==0 { words=vec_push<string>(words,"first"); 0 } else { 0 }
  rows=vec_push<Row>(rows,Row{text:string_concat("row", "!"),n:i});
  i=i+1; 0
 }
 if vec_len<string>(words)==1usize && vec_len<Row>(rows)==2usize {7}else{0}
}
"#;
fn checked() -> ResolvedProgram {
    let parsed = crate::check(SOURCE, "owned-loop.spx").unwrap();
    let resolved = crate::hir::resolve(&parsed).unwrap();
    crate::hir::validate(&resolved).unwrap();
    resolved
}
#[test]
fn owned_payload_renewal_replays_exact_history_and_rejects_missing_proof() {
    let program = checked();
    let function = &program.functions[0];
    assert_eq!(bindings_in(&program, function).len(), 2);
    assert!(requires_with_admission(function, |op, element| {
        element_mode(&program.declarations, op, element)
    }));
    assert!(!requires_with_admission(function, |_, _| None));
    assert!(
        !requires(function),
        "declaration-free classifier cannot admit owned payloads"
    );
    let reservations = function
        .cleanup_plan
        .blocks
        .iter()
        .flat_map(|b| &b.transitions)
        .filter(|t| matches!(t, CleanupTransition::ReserveRenewal { .. }))
        .count();
    assert_eq!(reservations, 2);
    for mode in 0..3 {
        let mut forged = program.clone();
        for block in &mut forged.functions[0].cleanup_plan.blocks {
            if mode == 0 {
                block
                    .transitions
                    .retain(|t| !matches!(t, CleanupTransition::ReserveRenewal { .. }));
            }
            for transition in &mut block.transitions {
                if let CleanupTransition::Renew {
                    at,
                    source,
                    destination,
                } = transition
                {
                    if mode == 1 {
                        *transition = CleanupTransition::Transfer {
                            at: at.clone(),
                            source: source.clone(),
                            destination: destination.clone(),
                        };
                    } else if mode == 2 {
                        *destination = source.clone();
                    }
                }
            }
        }
        assert!(
            crate::cleanup_plan::validate_program(&forged).is_err(),
            "forgery {mode}"
        );
    }
    let mut drift = program.clone();
    forge_record_field_for_test(
        &mut drift.declarations,
        &DeclarationId::new("row"),
        ResolvedType::I64,
    );
    assert_eq!(bindings_in(&drift, function).len(), 1);
    assert!(crate::hir::validate(&drift).is_err());
}
fn normalized(found: BTreeMap<ExpressionId, &ResolvedBinding>) -> Vec<(String, String)> {
    found
        .into_iter()
        .map(|(at, binding)| (at.as_str().to_owned(), binding.id.as_str().to_owned()))
        .collect()
}
#[test]
fn funded_vec_receiver_matches_the_original_and_refuses_at_every_boundary() {
    use crate::hir::funded::payer::{assert_every_boundary, Payer};
    let program = checked();
    let function = &program.functions[0];
    let old = normalized(bindings_in(&program, function));
    assert_eq!(old.len(), 2);
    let (value, calls, charged) = assert_every_boundary(|reserve| {
        Ok(normalized(bindings_in_funded(&program, function, reserve)?))
    });
    assert_eq!(value, old, "entries and order are the original's");
    assert!(calls > 10 && charged > 0);
    // A refusal is never a manufactured smaller set.
    let mut refusing = Payer::refusing_at(0);
    assert!(bindings_in_funded(&program, function, &mut |bytes| refusing.pay(bytes)).is_err());
    // Stale subject: drifted declarations are re-derived, not trusted from a
    // previous run, and the funded route agrees with the original on them.
    let mut drift = program.clone();
    forge_record_field_for_test(
        &mut drift.declarations,
        &DeclarationId::new("row"),
        ResolvedType::I64,
    );
    let drifted = normalized(bindings_in(&drift, &drift.functions[0]));
    let (stale, _, _) = assert_every_boundary(|reserve| {
        Ok(normalized(bindings_in_funded(
            &drift,
            &drift.functions[0],
            reserve,
        )?))
    });
    assert_eq!(stale, drifted);
    assert_eq!(stale.len(), 1);
}
#[test]
fn owned_payload_renewal_requires_exact_element_mode_and_whole_source() {
    let program = checked();
    let function = &program.functions[0];
    let sites = bindings_in(&program, function);
    let at = sites
        .keys()
        .find(|at| sites[*at].ty == crate::vec_ops::resolved_vec(ResolvedType::String))
        .unwrap();
    let mut pending = vec![&function.body];
    let expression = loop {
        let expression = pending.pop().unwrap();
        if &expression.id == at {
            break expression;
        }
        push_resolved_expression_children_in_authored_order(expression, &mut pending);
    };
    let binding = sites[at];
    for mode in 0..3 {
        let mut forged = expression.clone();
        let ResolvedExprKind::Call { args, .. } = &mut forged.kind else {
            panic!("call")
        };
        match mode {
            0 => args[1].ownership = OwnershipMode::Value,
            1 => args[0].ownership = OwnershipMode::Borrow,
            2 => {
                let ResolvedExprKind::Place(place) = &mut args[0].kind else {
                    panic!("place")
                };
                place.root = function.result_id.clone();
            }
            _ => unreachable!(),
        }
        assert!(!same_cell(
            binding,
            &forged,
            Some(&|op, element| element_mode(&program.declarations, op, element))
        ));
    }
}

#[test]
fn lexical_continue_retains_exact_owned_payload_renewal_authority() {
    let source = SOURCE.replace("i=i+1; 0", "i=i+1; if i==1 { continue; }; 0");
    let parsed = crate::check(&source, "lexical-owned-loop.spx").unwrap();
    let program = crate::hir::resolve(&parsed).unwrap();
    crate::hir::validate(&program).unwrap();
    let function = &program.functions[0];
    assert_eq!(bindings_in(&program, function).len(), 2);
    assert!(
        !requires(function),
        "lexical control supplies no declaration authority"
    );
    assert!(!requires_with_admission(function, |_, _| None));
    assert_eq!(
        function.cleanup_plan.schema,
        crate::cleanup_plan::CLEANUP_PLAN_SCHEMA_V18
    );
    assert_eq!(
        function
            .cleanup_plan
            .blocks
            .iter()
            .flat_map(|block| &block.transitions)
            .filter(|transition| matches!(transition, CleanupTransition::ReserveRenewal { .. }))
            .count(),
        2
    );
}
/// A branch update is renewed where the two paths would disagree, and only
/// there: a plan that was complete without it keeps its bytes. Every program
/// also has to resolve, which builds and replays its plan (#3069).
#[test]
fn a_branch_update_is_renewed_only_where_its_paths_disagree() {
    const PUSH: &str = "y = vec_push<i64>(y, 1);";
    const READ: &str = "let r = map_has<string, i64>(a, \"q\");";
    let replaced = "let z = \"a\"; y = vec_with_capacity<i64>(9usize);";
    let cases = [
        // The key that the map read stays live behind the vector.
        (format!("{READ} let u = if r {{ {PUSH} 0 }} else {{ 0 }};"), 1),
        (
            format!("let u = if map_has<string, i64>(a, \"q\") {{ {PUSH} 0 }} else {{ 0 }};"),
            1,
        ),
        (
            format!("{READ} let u = if r {{ {PUSH} let v = if r {{ {PUSH} 0 }} else {{ 0 }}; v }} else {{ 0 }};"),
            2,
        ),
        // Both paths put the vector last, or one gives it away.
        (
            format!("{READ} let u = if r {{ {PUSH} 0 }} else {{ {PUSH} 0 }};"),
            0,
        ),
        (
            format!("{READ} let u = if r {{ {PUSH} 0 }} else {{ {PUSH} 0 }}; let v = if r {{ {PUSH} 0 }} else {{ 0 }};"),
            0,
        ),
        (
            format!("{READ} let u = if r {{ {PUSH} 0 }} else {{ eat(y) }};"),
            0,
        ),
        (
            format!("{READ} {PUSH} let u = if r {{ {PUSH} 0 }} else {{ 0 }};"),
            0,
        ),
        // The first update is renewed, so it does not put the vector last.
        (
            format!("let z = \"a\"; let r = true; let u = if r {{ {PUSH} let v = if r {{ {PUSH} 0 }} else {{ 0 }}; v }} else {{ 0 }};"),
            2,
        ),
        (
            format!("let z = vec_with_capacity<i64>(1usize); let r = eat(z) == 1; let u = if r {{ {PUSH} let v = if r {{ {PUSH} 0 }} else {{ 0 }}; v }} else {{ 0 }};"),
            1,
        ),
        // A move after the join leaves z live across both updates.
        (
            format!("let z = vec_with_capacity<i64>(1usize); let r = true; let u = if r {{ {PUSH} let v = if r {{ {PUSH} 0 }} else {{ 0 }}; v }} else {{ 0 }}; let t = eat(z);"),
            2,
        ),
        // A whole replacement keeps the place of the vector.
        (
            format!("{replaced} let u = if true {{ {PUSH} 0 }} else {{ 0 }};"),
            1,
        ),
    ];
    for (statements, renewed) in cases {
        let source = format!(
            "module branch.places;\n@id(\"eat\") fn eat(v: own Vec<i64>) -> i64 {{ 1 }}\n@id(\"app.main\") fn main() -> i64 {{\n let a = map_set<string, i64>(map_new<string, i64>(8usize), \"q\", 4);\n let mut y = vec_with_capacity<i64>(8usize);\n {statements}\n 0\n}}\n"
        );
        let parsed = crate::check(&source, "branch-places.spx").unwrap();
        let program =
            crate::hir::resolve(&parsed).unwrap_or_else(|error| panic!("{statements}: {error:?}"));
        crate::hir::validate(&program).unwrap();
        let function = program
            .functions
            .iter()
            .find(|function| function.id.as_str() == "app.main")
            .unwrap();
        assert_eq!(
            bindings_in(&program, function).len(),
            renewed,
            "{statements}"
        );
    }
}
