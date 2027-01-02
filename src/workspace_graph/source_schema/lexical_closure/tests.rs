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
    build(APP, PARTS)
}

fn build(app: &str, parts: &str) -> WorkspaceGraphBuild {
    let sources = [("app.spx", app), ("parts.spx", parts)].map(|(path, source)| WorkspaceSource {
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

type FunctionEdit = (&'static str, fn(&mut ResolvedFunction));

#[test]
fn a_return_beside_a_call_a_record_and_an_import_has_authority() {
    let schemas = built().source_graph_schemas().unwrap();
    assert_eq!(schemas.len(), 2);
    let unchanged = edited("exits.app", "exits.first", |_| {});
    assert!(unchanged.is_ok(), "{unchanged:?}");
}

#[test]
fn an_altered_exit_or_plan_has_no_authority() {
    let edits: [FunctionEdit; 11] = [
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

const STDIN: &str = "process.stdin.read";

/// The command calls a helper that reads stdin under its own permit.
/// Both modules have lexical exits. Only the helper opens the stream.
const STREAM_APP: &str = r#"module exits.app;
use function @id("exits.peek") from exits.parts as peek;
permit { process.stdin.read }
@id("exits.first") fn first() -> Bytes {
    let values = vec_push<Bytes>(vec_with_capacity<Bytes>(1usize), bytes_zeroed(1usize));
    for own item in vec_into_iter<Bytes>(values) {
        if true { return item; };
        0
    }
    bytes_zeroed(0usize)
}
@id("exits.command") fn command() -> i64 uses { process.stdin.read } {
    let ended = peek();
    let bytes = first();
    if ended { i64_from_usize(byte_len(bytes_as_slice(bytes))) } else { 2 }
}
@id("exits.main") fn main() -> i64 { 0 }
"#;

const STREAM_PARTS: &str = r#"module exits.parts;
permit { process.stdin.read }
@id("exits.peek") fn peek() -> bool uses { process.stdin.read } {
    let reader = stdin_stream_open();
    if stdin_stream_eof(reader) { return true; };
    false
}
"#;

/// The linked program has one flat permit set. It must not let the permit of
/// one module stand for an effect in another, in either direction.
#[test]
fn a_permit_of_another_module_gives_no_authority() {
    let mut build = build(STREAM_APP, STREAM_PARTS);
    assert_eq!(refusal(schemas(&build)), "accepted");
    for (owner, other) in [("exits.app", "exits.parts"), ("exits.parts", "exits.app")] {
        for (case, forged) in [
            ("no permit", vec![]),
            ("another permit", vec!["process.stdout.write".to_owned()]),
        ] {
            let held = std::mem::replace(&mut module(&mut build, owner).permits, forged);
            assert_eq!(held, [STDIN], "{owner}: {case}");
            assert_eq!(module(&mut build, other).permits, [STDIN]);
            assert_eq!(refusal(schemas(&build)), AUTHORITY, "{owner}: {case}");
            module(&mut build, owner).permits = held;
            assert_eq!(refusal(schemas(&build)), "accepted", "{owner}: restored");
        }
    }
}

/// An admitted effect does not stand for the plans beside it.
#[test]
fn an_effectful_closure_still_replays_every_retained_plan() {
    let edits: [(&str, &str, FunctionEdit); 6] = [
        (
            "exits.app",
            "exits.first",
            ("no control plan", |function| {
                function.cleanup_plan.lexical_control = None;
            }),
        ),
        (
            "exits.app",
            "exits.first",
            ("missing exit", |function| control(function).exits.clear()),
        ),
        (
            "exits.app",
            "exits.first",
            ("missing success exit", |function| {
                control(function).function_success_exits.pop();
            }),
        ),
        (
            "exits.app",
            "exits.first",
            ("no cleanup blocks", |function| {
                function.cleanup_plan.blocks.clear();
            }),
        ),
        (
            "exits.app",
            "exits.command",
            ("no command cleanup", |function| {
                function.cleanup_plan.blocks.clear();
            }),
        ),
        (
            "exits.parts",
            "exits.peek",
            ("no provider cleanup", |function| {
                function.cleanup_plan.blocks.clear();
            }),
        ),
    ];
    let mut build = build(STREAM_APP, STREAM_PARTS);
    assert_eq!(refusal(schemas(&build)), "accepted");
    for (owner, id, (case, edit)) in edits {
        let target = function(&mut build, owner, id);
        let plan = target.cleanup_plan.clone();
        edit(target);
        assert!(
            target.cleanup_plan != plan,
            "{case}: the edit has no effect"
        );
        assert_eq!(refusal(schemas(&build)), AUTHORITY, "{case}");
        function(&mut build, owner, id).cleanup_plan = plan;
        assert_eq!(refusal(schemas(&build)), "accepted", "{case}: restored");
    }
}

const TEXT_APP: &str = r#"module exits.app;
use function @id("exits.half") from exits.parts as half;
use function @id("exits.next") from exits.parts as next;
OWN
@id("exits.size") fn size(text: borrow str) -> i64 { if str_len_bytes(text) == 2 { 2 } else { 9 } }
@id("exits.word") fn word(count: i64) -> i64 {
    match count { 0 => { return size(str"ab"); }, _ => next(count), }
}
@id("exits.main") fn main() -> i64 { word(9) }
"#;
const COVERED: &str =
    r#"@id("exits.half") fn half(value: i64) -> i64 { if value < 1 { 0 } else { value - 1 } }"#;
const NEXT: &str = r#"@id("exits.next") fn next(value: i64) -> i64 { value + 1 }"#;

/// A module with static text, one own declaration, and a helper module.
fn text(own: &str, half: &str) -> WorkspaceGraphBuild {
    let parts = format!("module exits.parts;\n{half}\n{NEXT}\n");
    build(&TEXT_APP.replace("OWN", own), &parts)
}

fn module<'a>(build: &'a mut WorkspaceGraphBuild, name: &str) -> &'a mut WorkspaceResolvedModule {
    let mut modules = build.hir.modules.iter_mut();
    modules.find(|item| item.module == name).unwrap()
}

fn function<'a>(
    build: &'a mut WorkspaceGraphBuild,
    owner: &str,
    id: &str,
) -> &'a mut ResolvedFunction {
    let mut functions = module(build, owner).functions.iter_mut();
    functions.find(|item| item.id.as_str() == id).unwrap()
}

fn schemas(build: &WorkspaceGraphBuild) -> Result<(), Vec<Diagnostic>> {
    build.source_graph_schemas().map(|_| ())
}

const SITES: &str = "SPX-G410: retained static UTF-8 source-site authority disagrees";

/// Own declarations that the closed profile does not cover.
const OUTSIDE: [(&str, &str); 8] = [
    (
        "an outcome result",
        r#"@id("exits.own") fn local_value(n: i64) -> Option<i64> { if n > 3 { Option<i64>::Some { value: n } } else { Option<i64>::None {} } }"#,
    ),
    (
        "a result with an error",
        r#"@id("exits.own") fn local_value(n: i64) -> Result<i64, i64> { if n > 3 { Result<i64, i64>::Ok { value: n } } else { Result<i64, i64>::Err { error: n } } }"#,
    ),
    (
        "a generic function",
        r#"@id("exits.own") fn local_value<T>(value: T) -> T { value }"#,
    ),
    (
        "a class",
        r#"@id("exits.pt") class Pt { @id("exits.pt.x") x: i64, @id("exits.pt.get") fn get(self: Pt) -> i64 { self.x } }"#,
    ),
    (
        "a variant",
        r#"@id("exits.v") variant V { @id("exits.v.a") A, @id("exits.v.b") B { @id("exits.v.b.n") n: i64, }, }"#,
    ),
    (
        "a record with an outcome field",
        r#"@id("exits.pt") record Pt { @id("exits.pt.x") x: Option<i64>, }"#,
    ),
    (
        "a function parameter",
        r#"@id("exits.own") fn local_value(f: fn(i64) -> i64, n: i64) -> i64 { f(n) }"#,
    ),
    (
        "a record with nine fields",
        r#"@id("exits.pt") record Pt { @id("exits.pt.a") a: i64, @id("exits.pt.b") b: i64, @id("exits.pt.c") c: i64, @id("exits.pt.d") d: i64, @id("exits.pt.e") e: i64, @id("exits.pt.f") f: i64, @id("exits.pt.g") g: i64, @id("exits.pt.h") h: i64, @id("exits.pt.i") i: i64, }"#,
    ),
];

#[test]
fn a_declined_module_with_static_text_is_answered_by_the_linked_program() {
    for (case, own) in OUTSIDE {
        let mut build = text(own, COVERED);
        let held = module(&mut build, "exits.app").static_text.as_ref();
        let held = held.unwrap();
        assert!(held.declined && held.lexical.is_none(), "{case}");
        assert_eq!(refusal(schemas(&build)), "accepted", "{case}");

        // The absence alone, without the recorded reason, is a refusal.
        let held = module(&mut build, "exits.app").static_text.as_mut();
        held.unwrap().declined = false;
        assert_eq!(refusal(schemas(&build)), SITES, "{case}: not recorded");
        let held = module(&mut build, "exits.app").static_text.as_mut();
        held.unwrap().declined = true;

        // A changed plan of the exit, and of an imported function.
        let word = function(&mut build, "exits.app", "exits.word");
        let plan = word.cleanup_plan.clone();
        control(word).exits.clear();
        assert_eq!(refusal(schemas(&build)), SITES, "{case}: own plan");
        function(&mut build, "exits.app", "exits.word").cleanup_plan = plan;
        let next = function(&mut build, "exits.parts", "exits.next");
        let plan = next.cleanup_plan.clone();
        next.cleanup_plan.blocks.clear();
        assert_eq!(refusal(schemas(&build)), SITES, "{case}: provider plan");
        function(&mut build, "exits.parts", "exits.next").cleanup_plan = plan;

        // A changed body that keeps every plan, in a helper with source facts.
        increment(&mut build, "exits.parts", "exits.next");
        assert_eq!(refusal(schemas(&build)), SITES, "{case}: provider body");
    }
}

/// Make `value + 1` another sum. No plan depends on the number.
fn increment(build: &mut WorkspaceGraphBuild, owner: &str, id: &str) {
    let body = &mut function(build, owner, id).body;
    let ResolvedExprKind::Block { tail, .. } = &mut body.kind else {
        panic!("block")
    };
    let ResolvedExprKind::Binary { right, .. } = &mut tail.kind else {
        panic!("sum")
    };
    right.kind = ResolvedExprKind::Int(7);
}

/// The closed check covers this module. A record that claims the opposite, or
/// drops the facts, gives no authority.
#[test]
fn a_covered_module_cannot_claim_that_its_capture_declined() {
    let mut build = text("", COVERED);
    assert_eq!(refusal(schemas(&build)), "accepted");
    let held = module(&mut build, "exits.app").static_text.as_mut();
    let held = held.unwrap();
    assert!(!held.declined);
    let facts = held.lexical.take();
    assert!(facts.is_some());
    assert_eq!(refusal(schemas(&build)), SITES, "no facts");
    let held = module(&mut build, "exits.app").static_text.as_mut();
    held.unwrap().declined = true;
    assert_eq!(refusal(schemas(&build)), SITES, "no facts, said to decline");
    let held = module(&mut build, "exits.app").static_text.as_mut();
    held.unwrap().lexical = facts;
    function(&mut build, "exits.app", "exits.word")
        .name
        .push('x');
    assert_eq!(refusal(schemas(&build)), SITES, "facts and a claim");
}

/// Imported helpers that the closed profile does not cover. `next` stays inside.
#[test]
fn a_helper_outside_the_closed_profile_is_answered_by_the_linked_program() {
    let word = r#"@id("exits.other") fn other(count: i64) -> i64 { half(count) }"#;
    for (case, half) in [
        (
            "a return",
            r#"@id("exits.half") fn half(n: i64) -> i64 { match n { 0 => { return 1; }, _ => n / 2, } }"#,
        ),
        (
            "a loop with a return",
            r#"@id("exits.half") fn half(n: i64) -> i64 { let mut i = 0; while i < n { i = i + 1; if i == 3 { return 7; } else { 0 } } i }"#,
        ),
        (
            "a string",
            r#"@id("exits.half") fn half(n: i64) -> i64 { let s = "abc"; string_len(s) + n }"#,
        ),
        (
            "a literal",
            r#"@id("exits.half") fn half(n: i64) -> i64 { if str_len_bytes(str"abcd") == 4 { n } else { 0 } }"#,
        ),
        (
            "recursion",
            r#"@id("exits.half") fn half(n: i64) -> i64 { if n < 1 { 0 } else { 1 + half(n - 1) } }"#,
        ),
        (
            "a generic call",
            r#"@id("exits.keep") fn keep<T>(n: T) -> T { n } @id("exits.half") fn half(n: i64) -> i64 { keep<i64>(n) }"#,
        ),
        (
            "an outcome",
            r#"@id("exits.half") fn half(n: i64) -> i64 { let o = Option<i64>::Some { value: n }; match o { Option::Some { value } => value, Option::None {} => 0, } }"#,
        ),
    ] {
        let mut build = text(word, half);
        let held = module(&mut build, "exits.app").static_text.as_ref();
        let held = held.unwrap();
        assert!(!held.declined && held.lexical.is_some(), "{case}");
        assert_eq!(refusal(schemas(&build)), "accepted", "{case}");

        let target = function(&mut build, "exits.parts", "exits.half");
        let plan = target.cleanup_plan.clone();
        target.cleanup_plan.blocks.clear();
        assert_eq!(refusal(schemas(&build)), SITES, "{case}: helper plan");
        function(&mut build, "exits.parts", "exits.half").cleanup_plan = plan;

        // `next` is inside the profile. Without facts it cannot join the others.
        let facts = module(&mut build, "exits.parts").scalar_helpers.take();
        assert!(facts.is_some(), "{case}");
        assert_eq!(refusal(schemas(&build)), SITES, "{case}: no facts");
        module(&mut build, "exits.parts").scalar_helpers = facts;

        // Its body is compared with its facts, and so is the own body.
        let body = function(&mut build, "exits.parts", "exits.next")
            .body
            .clone();
        increment(&mut build, "exits.parts", "exits.next");
        assert_eq!(refusal(schemas(&build)), SITES, "{case}: other body");
        function(&mut build, "exits.parts", "exits.next").body = body;
        assert_eq!(refusal(schemas(&build)), "accepted", "{case}: restored");
        function(&mut build, "exits.app", "exits.other")
            .name
            .push('x');
        assert_eq!(refusal(schemas(&build)), SITES, "{case}: own name");
    }
}

/// An imported record has source facts exactly while its module is flat.
#[test]
fn an_imported_type_keeps_its_source_facts_beside_an_outside_helper() {
    let app = TEXT_APP.replace(
        "OWN",
        r#"use type @id("exits.row") from exits.parts as Row;
@id("exits.other") fn other(count: i64) -> i64 { let row = Row { n: half(count) }; row.n }"#,
    );
    let parts = format!(
        r#"module exits.parts;
@id("exits.row") record Row {{ @id("exits.row.n") n: i64, }}
@id("exits.half") fn half(n: i64) -> i64 {{ match n {{ 0 => {{ return 1; }}, _ => n / 2, }} }}
{NEXT}
"#
    );
    let mut flat = build(&app, &parts);
    assert_eq!(refusal(schemas(&flat)), "accepted");
    let facts = module(&mut flat, "exits.parts").record_closure.take();
    assert!(facts.is_some());
    assert_eq!(refusal(schemas(&flat)), SITES, "no facts");
    module(&mut flat, "exits.parts").record_closure = facts;
    module(&mut flat, "exits.parts").record_source_revision = Some([0; 32]);
    assert_eq!(refusal(schemas(&flat)), SITES, "another source");

    let row = parts.replace(
        "n: i64, }",
        r#"n: i64, @id("exits.row.o") o: Option<i64>, }"#,
    );
    let app = app.replace("half(count) }", "half(count), o: Option<i64>::None {} }");
    let mut outside = build(&app, &row);
    assert!(module(&mut outside, "exits.parts").record_closure.is_none());
    assert_eq!(refusal(schemas(&outside)), "accepted");
}
