//! The span reading of record invariants, without the derivation it doubts.
use super::replay_invariant_clauses;
use crate::hir::{self, ResolvedFunction, ResolvedProgram};

const SOURCE: &str = r#"module inv.app;
@id("inv.line") record Line { @id("inv.line.count") count: i64, @id("inv.line.price") price: i64, }
    requires count >= 0
    requires price >= 0
@id("inv.plain") record Plain { @id("inv.plain.x") x: i64, }
@id("inv.main") fn main() -> i64 { let line = Line { count: 1, price: 2 }; line.count }
"#;

type ProgramEdit = (&'static str, fn(&mut ResolvedProgram));

#[test]
fn a_lost_moved_or_invented_clause_is_refused_without_the_derivation() {
    let program = crate::check(SOURCE, "invariants.spx").unwrap();
    let resolved = hir::resolve(&program).unwrap();
    replay_invariant_clauses(&program, &resolved).unwrap();
    let edits: [ProgramEdit; 6] = [
        ("function removed", |program| {
            program
                .functions
                .retain(|function| function.id.as_str() != "inv.line#invariant");
        }),
        ("clause lost", |program| {
            invariant(program).requires.pop();
        }),
        ("clause repeated", |program| {
            let clause = invariant(program).requires[0].clone();
            invariant(program).requires.push(clause);
        }),
        ("clauses exchanged", |program| {
            invariant(program).requires.swap(0, 1);
        }),
        ("clause from elsewhere", |program| {
            let span = invariant(program).body.span;
            invariant(program).requires[1].span = crate::ast::Span {
                start: span.start + 1,
                ..span
            };
        }),
        ("function for a record without clauses", |program| {
            let mut forged = invariant(program).clone();
            forged.id = hir::DeclarationId::new("inv.plain#invariant");
            program.functions.push(forged);
        }),
    ];
    for (case, edit) in edits {
        let mut graph = resolved.clone();
        edit(&mut graph);
        let Err(errors) = replay_invariant_clauses(&program, &graph) else {
            panic!("accepted: {case}");
        };
        assert_eq!(errors[0].code, "SPX-G173", "{case}");
    }
}

fn invariant(program: &mut ResolvedProgram) -> &mut ResolvedFunction {
    program
        .functions
        .iter_mut()
        .find(|function| function.id.as_str() == "inv.line#invariant")
        .unwrap()
}
