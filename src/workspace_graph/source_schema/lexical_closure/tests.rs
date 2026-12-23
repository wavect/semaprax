//! A retained lexical exit beside a call, a record or an import has authority
//! only while every function of its module equals the linked one.
use super::*;
use crate::hir::{lexical_exit::ControlTarget, ResolvedExpr, ResolvedExprKind, ResolvedFunction};
use std::path::Path;

const PARTS: &str = r#"module exits.parts;
@id("exits.row") record Row { @id("exits.row.n") n: i64, }
@id("exits.half") fn half(value: i64) -> i64 {
    match value { 0 => { return 0; }, other => other / 2, }
}
"#;

const APP: &str = r#"module exits.app;
use function @id("exits.half") from exits.parts as half;
use type @id("exits.row") from exits.parts as Row;
@id("exits.other") fn other(limit: i64) -> i64 { half(limit) }
@id("exits.first") fn first(limit: i64) -> i64 {
    let row = Row { n: limit };
    let mut at = 0;
    while at < row.n {
        at = at + 1;
        match at { 4 => { return half(at); }, _ => 0, }
    }
    at
}
@id("exits.main") fn main() -> i64 { first(9) }
"#;

fn built() -> WorkspaceGraphBuild {
    let sources = [("app.spx", APP), ("parts.spx", PARTS)].map(|(path, source)| WorkspaceSource {
        path: path.to_owned(),
        source: crate::format::canonical(&crate::parse(source, Path::new(path)).unwrap()),
    });
    build_owned(sources.into()).unwrap()
}

fn edited(module: &str, id: &str, edit: fn(&mut ResolvedFunction)) -> Result<(), Vec<Diagnostic>> {
    let mut build = built();
    let mut modules = build.hir.modules.iter_mut();
    let module = modules.find(|item| item.module == module).unwrap();
    let mut functions = module.functions.iter().cloned().collect::<Vec<_>>();
    let mut targets = functions.iter_mut();
    edit(targets.find(|item| item.id.as_str() == id).unwrap());
    module.functions = functions.into();
    build.source_graph_schemas().map(|_| ())
}

const AUTHORITY: &str = "SPX-G410: lexical composition requires retained typed program authority";

/// The one diagnostic, so that an earlier schema check cannot stand in for the
/// authority.
fn refusal(result: Result<(), Vec<Diagnostic>>) -> String {
    let Err(diagnostics) = result else {
        return "accepted".to_owned();
    };
    let lines = diagnostics
        .iter()
        .map(|item| format!("{}: {}", item.code, item.message));
    lines.collect::<Vec<_>>().join("\n")
}

/// Edit the one lexical exit of a body.
fn exit(function: &mut ResolvedFunction, edit: impl Fn(&mut ResolvedExprKind)) {
    fn visit(expression: &mut ResolvedExpr, edit: &dyn Fn(&mut ResolvedExprKind)) -> usize {
        match &mut expression.kind {
            kind @ ResolvedExprKind::LexicalExit { .. } => {
                edit(kind);
                1
            }
            ResolvedExprKind::Block { statements, tail } => {
                let mut found = visit(tail, edit);
                for statement in statements {
                    found += match statement {
                        hir::ResolvedStatement::Let { value, .. } => visit(value, edit),
                        hir::ResolvedStatement::LexicalWhile { body, .. } => visit(body, edit),
                        _ => 0,
                    };
                }
                found
            }
            ResolvedExprKind::Match { arms, .. } => {
                arms.iter_mut().map(|arm| visit(&mut arm.value, edit)).sum()
            }
            _ => 0,
        }
    }
    assert_eq!(visit(&mut function.body, &edit), 1);
}

fn control(function: &mut ResolvedFunction) -> &mut crate::cleanup_plan::LexicalControlPlan {
    function.cleanup_plan.lexical_control.as_mut().unwrap()
}

#[test]
fn a_return_beside_a_call_a_record_and_an_import_has_authority() {
    let schemas = built().source_graph_schemas().unwrap();
    assert_eq!(schemas.len(), 2);
    let unchanged = edited("exits.app", "exits.first", |_| {});
    assert!(unchanged.is_ok(), "{unchanged:?}");
}

#[test]
fn an_altered_exit_or_plan_has_no_authority() {
    let edits: [(&str, fn(&mut ResolvedFunction)); 11] = [
        ("no control plan", |function| {
            function.cleanup_plan.lexical_control = None;
        }),
        ("missing exit", |function| {
            control(function).exits.clear();
        }),
        ("additional exit", |function| {
            let copy = control(function).exits[0].clone();
            control(function).exits.push(copy);
        }),
        ("another kind", |function| {
            control(function).exits[0].kind = crate::ast::LexicalExitKind::Break;
        }),
        ("missing loop", |function| control(function).loops.clear()),
        ("missing success exit", |function| {
            control(function).function_success_exits.pop();
        }),
        ("missing abrupt region", |function| {
            control(function).abrupt_only_regions.clear();
        }),
        ("no blocks", |function| function.cleanup_plan.blocks.clear()),
        ("the loop as target", |function| {
            let site = function.body.id.clone();
            exit(function, |kind| {
                let ResolvedExprKind::LexicalExit { target, .. } = kind else {
                    unreachable!()
                };
                let ControlTarget::Function(owner) = target.clone() else {
                    panic!("return")
                };
                *target = ControlTarget::Loop {
                    owner,
                    site: site.clone(),
                };
            });
        }),
        ("another completion", |function| {
            exit(function, |kind| {
                let ResolvedExprKind::LexicalExit { kind, .. } = kind else {
                    unreachable!()
                };
                *kind = crate::ast::LexicalExitKind::Continue;
            });
        }),
        ("no operand", |function| {
            exit(function, |kind| {
                let ResolvedExprKind::LexicalExit { value, .. } = kind else {
                    unreachable!()
                };
                *value = None;
            });
        }),
    ];
    let refusals = edits.map(|(case, edit)| {
        let result = edited("exits.app", "exits.first", edit);
        (case, refusal(result))
    });
    for (case, refusal) in &refusals {
        assert_eq!(refusal, AUTHORITY, "{case}: {refusals:#?}");
    }
}

/// The exit is untouched; a neighbour with another plan ends the authority.
#[test]
fn a_function_without_an_exit_must_equal_its_linked_counterpart_too() {
    let result = edited("exits.app", "exits.other", |function| {
        function.cleanup_plan.blocks.clear();
    });
    assert_eq!(refusal(result), AUTHORITY);
    let result = edited("exits.parts", "exits.half", |function| {
        control(function).exits.clear();
    });
    assert_eq!(refusal(result), AUTHORITY);
}

/// The linked program answers for the functions it holds and no other.
#[test]
fn authority_is_for_one_exact_module() {
    let build = built();
    let modules = &build.hir.modules;
    let module = |name: &str| modules.iter().find(|module| module.module == name).unwrap();
    let facts = &build.hir.declarations;
    let mut linked = Linked::default();
    let program = linked
        .program(module("exits.parts"), modules, facts)
        .unwrap();
    let program = program.unwrap();
    assert!(answers(&program, module("exits.parts")));
    assert!(answers(&program, module("exits.app")));
    let mut partial = (*program).clone();
    partial
        .functions
        .retain(|function| function.id.as_str() != "exits.half");
    assert!(!answers(&partial, module("exits.parts")));
    assert!(answers(&partial, module("exits.app")));
}
