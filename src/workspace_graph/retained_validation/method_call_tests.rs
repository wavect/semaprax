//! Calls of imported functions in class methods, against each of the three
//! call-edge validators on its own.
use std::collections::BTreeSet;
use std::path::Path;

use super::super::{
    build_owned, index_authored, synthetic_program, verify_resolved_call_edges, WorkspaceEdge,
    WorkspaceGraphBuild, WorkspaceSource,
};
use super::{compact_calls, validate_retained_call_projection, validate_retained_facts};
use crate::ast::Program;
use crate::hir::{self, ResolvedExprKind, ResolvedFunction};

const RULES: &str = r#"module till.rules;

@id("till.valid")
fn valid(value: i64) -> bool
{
    value < 100
}

@id("till.other")
fn other(value: i64) -> bool
{
    value > 100
}

@id("till.twice")
fn twice(value: i64) -> i64
{
    value * 2
}

@id("till.half")
fn half(value: i64) -> i64
{
    value / 2
}
"#;

const APP: &str = r#"module till.app;
use function @id("till.half") from till.rules as half;
use function @id("till.other") from till.rules as other;
use function @id("till.twice") from till.rules as twice;
use function @id("till.valid") from till.rules as valid;

@id("till.till")
class Till {
    @id("till.till.sum")
    sum: i64,

    @id("till.till.doubled")
    fn doubled(self: Till) -> i64
        requires valid(self.sum)
{
        twice(self.sum)
    }
}

@id("till.free")
fn free(sum: i64) -> i64
{
    half(sum)
}

@id("till.main")
fn main() -> i64
{
    let till = Till { sum: 4 };
    if other(1) { 0 } else { till.doubled() + free(2) }
}
"#;

const METHOD: &str = "till.till.doubled";

fn sources() -> Vec<WorkspaceSource> {
    [("app.spx", APP), ("rules.spx", RULES)]
        .map(|(path, source)| WorkspaceSource {
            path: path.to_owned(),
            source: source.to_owned(),
        })
        .into()
}

fn parsed() -> Vec<Program> {
    sources()
        .iter()
        .map(|source| crate::parse(&source.source, Path::new(&source.path)).unwrap())
        .collect()
}

fn calls(build: &WorkspaceGraphBuild) -> Vec<WorkspaceEdge> {
    build
        .edges
        .iter()
        .filter(|edge| edge.kind == "call")
        .cloned()
        .collect()
}

/// Emitted edges against the authored sources.
fn source_replay(build: &WorkspaceGraphBuild, edges: &[WorkspaceEdge]) -> bool {
    compact_calls::reconstruct(&parsed(), &build.hir.modules, edges).is_ok()
}

/// Emitted edges against the retained bodies.
fn body_replay(build: &WorkspaceGraphBuild, edges: &[WorkspaceEdge]) -> bool {
    validate_retained_call_projection(&parsed(), &build.hir.modules, edges).is_ok()
}

/// Resolved bodies against the authored sources, after `edit`.
fn resolved_replay(edit: impl Fn(&mut ResolvedFunction)) -> bool {
    let programs = parsed();
    let authored = index_authored(&programs).unwrap();
    let synthetic = synthetic_program(&programs[0], &authored, &programs).unwrap();
    let mut resolved = hir::resolve(&synthetic).unwrap();
    edit(method(resolved.functions.iter_mut()));
    verify_resolved_call_edges(&programs[0], &resolved, &authored).is_ok()
}

fn method<'a>(
    mut functions: impl Iterator<Item = &'a mut ResolvedFunction>,
) -> &'a mut ResolvedFunction {
    functions
        .find(|function| function.id.as_str() == METHOD)
        .unwrap()
}

type EdgeEdit = (&'static str, fn(&mut Vec<WorkspaceEdge>, usize));
type FunctionEdit = (&'static str, fn(&mut ResolvedFunction));

#[test]
fn a_method_call_of_an_import_is_an_edge_of_the_method() {
    let build = build_owned(sources()).unwrap();
    let edges = calls(&build);
    let of_method = edges
        .iter()
        .filter(|edge| edge.caller == METHOD)
        .map(|edge| (edge.site, edge.target.as_str(), edge.ast_path.as_str()))
        .collect::<BTreeSet<_>>();
    assert_eq!(
        of_method,
        BTreeSet::from([
            ("body", "till.twice", "body.tail"),
            ("requires", "till.valid", "requires.0"),
        ])
    );
    assert!(source_replay(&build, &edges));
    assert!(body_replay(&build, &edges));
    assert!(resolved_replay(|_| {}));
}

#[test]
fn both_edge_validators_refuse_a_hostile_method_edge() {
    let build = build_owned(sources()).unwrap();
    let edits: [EdgeEdit; 6] = [
        ("missing", |edges, at| {
            edges.remove(at);
        }),
        ("duplicated", |edges, at| {
            let copy = edges[at].clone();
            edges.push(copy);
        }),
        ("forged", |edges, at| {
            let mut forged = edges[at].clone();
            forged.target = "till.half".to_owned();
            edges.push(forged);
        }),
        ("redirected", |edges, at| {
            edges[at].target = match edges[at].site {
                "requires" => "till.other",
                _ => "till.half",
            }
            .to_owned();
        }),
        ("another caller", |edges, at| {
            edges[at].caller = "till.free".to_owned();
        }),
        ("another expression", |edges, at| {
            edges[at].expression = super::super::edge_expression_identity(METHOD, "body.s0.value");
        }),
    ];
    for site in ["requires", "body"] {
        for (case, edit) in edits {
            let mut edges = calls(&build);
            let at = edges
                .iter()
                .position(|edge| edge.caller == METHOD && edge.site == site)
                .unwrap();
            edit(&mut edges, at);
            assert!(!source_replay(&build, &edges), "source: {case} {site}");
            assert!(!body_replay(&build, &edges), "body: {case} {site}");
        }
    }
}

#[test]
fn both_body_validators_refuse_a_hostile_method_body() {
    let edits: [FunctionEdit; 5] = [
        ("redirected body call", |method| {
            *callee(tail(&mut method.body)) = hir::DeclarationId::new("till.half");
        }),
        ("redirected contract call", |method| {
            *callee(&mut method.requires[0]) = hir::DeclarationId::new("till.other");
        }),
        ("missing body call", |method| {
            tail(&mut method.body).kind = ResolvedExprKind::Int(8);
        }),
        ("missing contract call", |method| {
            method.requires[0].kind = ResolvedExprKind::Bool(true);
        }),
        ("forged contract call", |method| {
            let copy = method.requires[0].clone();
            method.requires.push(copy);
        }),
    ];
    for (case, edit) in edits {
        assert!(!resolved_replay(edit), "resolved: {case}");
        let mut build = build_owned(sources()).unwrap();
        let edges = calls(&build);
        let module = build
            .hir
            .modules
            .iter_mut()
            .find(|module| module.module == "till.app")
            .unwrap();
        let mut functions = module.functions.iter().cloned().collect::<Vec<_>>();
        edit(method(functions.iter_mut()));
        module.functions = functions.into();
        assert!(!body_replay(&build, &edges), "body: {case}");
    }
}

fn tail(body: &mut hir::ResolvedExpr) -> &mut hir::ResolvedExpr {
    let ResolvedExprKind::Block { tail, .. } = &mut body.kind else {
        panic!("block")
    };
    tail
}

fn callee(call: &mut hir::ResolvedExpr) -> &mut hir::DeclarationId {
    let ResolvedExprKind::Call { callee, .. } = &mut call.kind else {
        panic!("call")
    };
    callee
}

const COIN: &str = r#"module till.coin;

@id("till.coin")
record Coin {
    @id("till.coin.value")
    value: i64,
}

@id("till.note")
record Note {
    @id("till.note.value")
    value: i64,
}

@id("till.none")
fn none() -> i64
{
    0
}
"#;

const PURSE: &str = r#"module till.purse;
use type @id("till.coin") from till.coin as Coin;
use type @id("till.note") from till.coin as Note;

@id("till.purse")
class Purse {
    @id("till.purse.sum")
    sum: i64,

    @id("till.purse.change")
    fn change(self: Purse, paid: Coin) -> Coin
{
        let coin: Coin = Coin { value: paid.value - self.sum };
        coin
    }
}

@id("till.main")
fn main() -> i64
{
    0
}
"#;

#[test]
fn an_imported_type_of_a_method_is_an_edge_of_the_method() {
    const CHANGE: &str = "till.purse.change";
    let sources = [("coin.spx", COIN), ("purse.spx", PURSE)].map(|(path, source)| {
        let program = crate::parse(source, Path::new(path)).unwrap();
        WorkspaceSource {
            path: path.to_owned(),
            source: crate::format::canonical(&program),
        }
    });
    let programs = sources
        .iter()
        .map(|source| crate::parse(&source.source, Path::new(&source.path)).unwrap())
        .collect::<Vec<_>>();
    let build = build_owned(sources.into()).unwrap();
    let accepted =
        |edges: &[_]| validate_retained_facts(&programs, &build.hir.modules, edges).is_ok();
    assert!(accepted(&build.edges));
    let types = (0..build.edges.len())
        .filter(|at| {
            let edge = &build.edges[*at];
            edge.kind == "type_reference" && edge.caller == CHANGE
        })
        .collect::<Vec<_>>();
    let paths = types
        .iter()
        .map(|at| build.edges[*at].ast_path.as_str())
        .collect::<BTreeSet<_>>();
    // The receiver has the type of its own module, so it is no edge.
    for path in [
        "function.till.purse.change.param.1",
        "function.till.purse.change.return",
    ] {
        assert!(paths.contains(path), "{paths:?}");
    }
    assert!(
        paths.iter().any(|path| path.starts_with("body.")),
        "{paths:?}"
    );
    for at in types {
        let edits: [EdgeEdit; 4] = [
            ("missing", |edges, at| {
                edges.remove(at);
            }),
            ("duplicated", |edges, at| {
                let copy = edges[at].clone();
                edges.push(copy);
            }),
            ("redirected", |edges, at| {
                edges[at].target = "till.note".to_owned();
            }),
            ("another caller", |edges, at| {
                edges[at].caller = "till.main".to_owned();
            }),
        ];
        for (case, edit) in edits {
            let mut edges = build.edges.clone();
            edit(&mut edges, at);
            assert!(!accepted(&edges), "{case}: {:?}", build.edges[at]);
        }
    }
}
