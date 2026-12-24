//! Hostile graphs against each workspace validator on its own.
use std::path::Path;

use super::super::validation::WorkspaceValidationIndex;
use super::super::{
    index_authored, reconstruct_workspace_declaration_facts, synthetic_program,
    verify_resolved_call_edges,
};
use crate::ast::Program;
use crate::diagnostic::Diagnostic;
use crate::hir::{self, ResolvedExprKind, ResolvedProgram};
use crate::project::incremental::checked_hir::ResolvedModuleInput;

const RULES: &str = r#"module inv.rules;
@id("inv.valid") fn valid(count: i64) -> bool { count < 100 }
@id("inv.other") fn other(count: i64) -> bool { count > 100 }
"#;

const APP: &str = r#"module inv.app;
use function @id("inv.valid") from inv.rules as valid;
use function @id("inv.other") from inv.rules as other;
@id("inv.line") record Line {
    @id("inv.line.count") count: i64,
    @id("inv.line.price") price: i64,
}
    requires valid(count)
    requires match count { 13 => false, _ => true, }
    requires price >= 0
@id("inv.plain") record Plain { @id("inv.plain.x") x: i64, }
@id("inv.made") fn made(count: i64) -> i64 {
    let line = Line { count: count, price: 1 };
    line.count
}
@id("inv.set") fn set(count: i64) -> i64 {
    let mut line = Line { count: 1, price: 1 };
    line.count = count;
    line.count
}
@id("inv.main") fn main() -> i64 { made(1) + set(2) }
"#;

type Resolved = Vec<(String, ResolvedProgram)>;
type Validator = fn(&[Program], Resolved) -> Result<(), Vec<Diagnostic>>;

/// The compact declaration index, the declaration reconstruction and the call
/// edge replay. Each one must refuse without the help of the others.
const VALIDATORS: [(&str, Validator); 3] = [
    ("declaration index", |programs, modules| {
        let authored = index_authored(programs)?;
        let mut index = WorkspaceValidationIndex::new(programs)?;
        for (module, resolved) in &modules {
            index.record_module_authored(module, resolved, programs, &authored, None)?;
        }
        index.finish(programs).map(|_| ())
    }),
    ("declaration reconstruction", |programs, modules| {
        let authored = index_authored(programs)?;
        let modules = modules
            .into_iter()
            .map(|(module, resolved)| (module, ResolvedModuleInput::Owned(resolved)))
            .collect::<Vec<_>>();
        reconstruct_workspace_declaration_facts(&modules, programs, &authored).map(|_| ())
    }),
    ("call edge replay", |programs, modules| {
        let authored = index_authored(programs)?;
        for (program, (_, resolved)) in programs.iter().zip(&modules) {
            verify_resolved_call_edges(program, resolved, &authored)?;
        }
        Ok(())
    }),
];

fn parsed(app: &str) -> Vec<Program> {
    [("rules.spx", RULES), ("app.spx", app)]
        .map(|(path, source)| crate::parse(source, Path::new(path)).unwrap())
        .into()
}

fn resolved(programs: &[Program]) -> Resolved {
    let authored = index_authored(programs).unwrap();
    programs
        .iter()
        .map(|program| {
            let synthetic = synthetic_program(program, &authored, programs).unwrap();
            (program.module.clone(), hir::resolve(&synthetic).unwrap())
        })
        .collect()
}

/// Every validator refuses `graph` for the authored `APP`.
fn refuse(case: &str, graph: &Resolved) {
    let programs = parsed(APP);
    for (validator, run) in VALIDATORS {
        let Err(errors) = run(&programs, graph.clone()) else {
            panic!("{validator} accepted: {case}");
        };
        assert_eq!(errors[0].code, "SPX-G173", "{validator}: {case}");
    }
}

fn replaced(from: &str, to: &str) -> String {
    assert_eq!(APP.matches(from).count(), 1, "{from}");
    APP.replacen(from, to, 1)
}

fn position(program: &ResolvedProgram, id: &str) -> usize {
    program
        .functions
        .iter()
        .position(|function| function.id.as_str() == id)
        .unwrap()
}

type ProgramEdit = (&'static str, fn(&mut ResolvedProgram));

#[test]
fn every_validator_accepts_the_declared_invariant_functions() {
    let programs = parsed(APP);
    for (validator, run) in VALIDATORS {
        let result = run(&programs, resolved(&programs));
        assert!(result.is_ok(), "{validator}: {result:?}");
    }
}

/// Each graph is complete and consistent, but states another declaration.
#[test]
fn every_validator_refuses_the_graph_of_another_declaration() {
    for (case, from, to) in [
        (
            "missing",
            "    requires valid(count)\n    requires match count { 13 => false, _ => true, }\n    requires price >= 0\n",
            "",
        ),
        ("forged", "x: i64, }\n", "x: i64, }\n    requires x >= 0\n"),
        ("dropped clause", "    requires price >= 0\n", ""),
        (
            "additional clause",
            "requires price >= 0\n",
            "requires price >= 0\n    requires price >= 1\n",
        ),
        ("altered literal", "price >= 0", "price >= 1"),
        ("altered operator", "price >= 0", "price > 0"),
        ("altered pattern", "13 => false", "14 => false"),
        ("altered arm", "13 => false", "13 => true"),
        ("altered field", "price >= 0", "count >= 0"),
        (
            "altered callee",
            "requires valid(count)",
            "requires other(count)",
        ),
        (
            "altered argument",
            "requires valid(count)",
            "requires valid(price)",
        ),
        ("altered clause form", "price >= 0", "!(price < 0)"),
    ] {
        refuse(case, &resolved(&parsed(&replaced(from, to))));
    }
}

/// The declaration index of these graphs is intact; only a function differs.
#[test]
fn every_validator_refuses_an_edited_invariant_function() {
    let edits: [ProgramEdit; 9] = [
        ("missing invariant function", |program| {
            let at = position(program, "inv.line#invariant");
            program.functions.remove(at);
        }),
        ("missing check function", |program| {
            let at = position(program, "inv.line#check");
            program.functions.remove(at);
        }),
        ("duplicate invariant function", |program| {
            let at = position(program, "inv.line#invariant");
            let copy = program.functions[at].clone();
            program.functions.push(copy);
        }),
        ("function forged for another record", |program| {
            let at = position(program, "inv.line#invariant");
            let mut copy = program.functions[at].clone();
            copy.id = hir::DeclarationId::new("inv.plain#invariant");
            copy.name = "Plain#invariant".to_owned();
            program.functions.push(copy);
        }),
        ("clauses removed", |program| {
            let at = position(program, "inv.line#invariant");
            program.functions[at].requires.clear();
        }),
        ("renamed", |program| {
            let at = position(program, "inv.line#invariant");
            program.functions[at].name = "Plain#invariant".to_owned();
        }),
        ("check without its precondition", |program| {
            let at = position(program, "inv.line#check");
            program.functions[at].requires.clear();
        }),
        ("unchecked literal", |program| {
            let at = position(program, "inv.made");
            unwrap_let(&mut program.functions[at].body);
        }),
        ("unchecked field assignment", |program| {
            let at = position(program, "inv.set");
            let ResolvedExprKind::Block { statements, .. } = &mut program.functions[at].body.kind
            else {
                panic!("block")
            };
            for statement in statements {
                let hir::ResolvedStatement::Assign { value, .. } = statement else {
                    continue;
                };
                let ResolvedExprKind::Block { statements, .. } = &value.kind else {
                    panic!("checked assignment")
                };
                let hir::ResolvedStatement::Let {
                    value: assigned, ..
                } = &statements[0]
                else {
                    panic!("assigned value")
                };
                *value = assigned.clone();
            }
        }),
    ];
    for (case, edit) in edits {
        let mut graph = resolved(&parsed(APP));
        edit(&mut graph[1].1);
        refuse(case, &graph);
    }
}

/// Replace `let line = Line#check(Line { .. })` by its unchecked literal.
fn unwrap_let(body: &mut hir::ResolvedExpr) {
    let ResolvedExprKind::Block { statements, .. } = &mut body.kind else {
        panic!("block")
    };
    let hir::ResolvedStatement::Let { value, .. } = &mut statements[0] else {
        panic!("let")
    };
    let ResolvedExprKind::Call { args, .. } = &value.kind else {
        panic!("checked literal")
    };
    *value = args[0].clone();
}
