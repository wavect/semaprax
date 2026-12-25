use semaprax::hir::{self, OwnershipMode, ResolvedExprKind, ResolvedStatement, ResolvedType};
use semaprax::{format, graph, parse, verify};
use std::path::Path;
const SOURCE: &str = r#"module test.owned_box;
@id("app.main") fn main()->i64 { let value = box_new<i64>(7); let seen = box_get<i64>(value); let inner = box_into_inner<i64>(value); if seen == inner { inner } else { 0 } }
"#;
fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("owned-box.spx")).unwrap()
}
fn errors(source: &str) -> Vec<&'static str> {
    verify::verify(&program(source))
        .into_iter()
        .filter(|d| d.severity.is_error())
        .map(|d| d.code)
        .collect()
}
#[test]
fn exact_source_hir_graph_and_legacy_selection() {
    let parsed = program(SOURCE);
    assert!(verify::verify(&parsed).is_empty());
    let canonical = format::canonical(&parsed);
    assert!(canonical.contains("box_into_inner<i64>(value)"));
    let resolved = hir::resolve(&program(&canonical)).unwrap();
    let ty = ResolvedType::Nominal {
        declaration: hir::DeclarationId::new("core.box"),
        arguments: vec![ResolvedType::I64],
    };
    let facts = resolved.declarations.type_facts(&ty).unwrap();
    assert!(!facts.copy && facts.needs_drop && facts.sized && !facts.contains_resource);
    let main = resolved
        .functions
        .iter()
        .find(|f| f.name == "main")
        .unwrap();
    let ResolvedExprKind::Block { statements, .. } = &main.body.kind else {
        panic!()
    };
    let ResolvedStatement::Let { value, .. } = &statements[0] else {
        panic!()
    };
    let ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance,
        ..
    } = &value.kind
    else {
        panic!()
    };
    assert_eq!(callee.as_str(), "core.box.new");
    assert_eq!(type_arguments, &[ResolvedType::I64]);
    assert!(instance.is_none());
    assert_eq!(value.ownership, OwnershipMode::Own);
    let json = graph::to_json(&parsed).unwrap();
    assert!(json.contains("semaprax.prelude.v4") && json.contains("core.box.new"));
    let legacy=program("module legacy.box; @id(\"legacy.box\") record Box<T>{@id(\"legacy.box.value\") value:T,}@id(\"app.main\") fn main()->i64{0}");
    assert!(verify::verify(&legacy).is_empty());
    assert!(graph::to_json(&legacy)
        .unwrap()
        .contains("semaprax.prelude.v1"));
}
#[test]
fn source_and_hir_hostiles_fail_closed() {
    assert!(errors(&SOURCE.replace("box_new<i64>", "box_new")).contains(&"SPX-T285"));
    assert!(errors(&SOURCE.replace("<i64>", "<Bytes>")).contains(&"SPX-T285"));
    assert!(errors(&SOURCE.replace("box_new<i64>(7)", "box_new<i64>(7, 8)")).contains(&"SPX-T285"));
    let collision = SOURCE.replace(
        "@id(\"app.main\")",
        "@id(\"bad.box\") record Box<T>{@id(\"bad.box.value\") value:T,}\n@id(\"app.main\")",
    );
    assert!(errors(&collision).contains(&"SPX-S113"));
    let mut resolved = hir::resolve(&program(SOURCE)).unwrap();
    let main = resolved
        .functions
        .iter_mut()
        .find(|f| f.name == "main")
        .unwrap();
    let ResolvedExprKind::Block { statements, .. } = &mut main.body.kind else {
        panic!()
    };
    let ResolvedStatement::Let { value, .. } = &mut statements[0] else {
        panic!()
    };
    let ResolvedExprKind::Call { type_arguments, .. } = &mut value.kind else {
        panic!()
    };
    type_arguments[0] = ResolvedType::Bytes;
    assert_eq!(hir::validate(&resolved).unwrap_err().code, "SPX-H006");

    let reused = r#"module hostile.box.reuse;
@id("hostile.main") fn main()->i64 { let value=box_new<i64>(1); let inner=box_into_inner<i64>(value); inner + box_get<i64>(value) }
"#;
    assert!(!errors(reused).is_empty());

    let escaping = r#"module hostile.box.escape;
@id("hostile.leak") fn leak(value: borrow Box<i64>)->Box<i64> { value }
@id("hostile.main") fn main()->i64 { let value=box_new<i64>(1); box_into_inner<i64>(leak(value)) }
"#;
    assert!(!errors(escaping).is_empty());

    for forged_wrapper in [
        r#"module std.mem;
@id("std.mem.box.lookalike") fn new<T>(value:T)->Box<T>{box_new<T>(value)}
"#,
        r#"module std.mem;
@id("std.mem.box.new") fn new<T>(value:T)->Box<T>{value}
"#,
    ] {
        assert!(errors(forged_wrapper).contains(&"SPX-T286"));
    }

    let wrapper = r#"module std.mem;
@id("std.mem.box.new") fn new<T>(value:T)->Box<T>{box_new<T>(value)}
@id("app.main") fn main()->i64{0}
"#;
    let mut forged_wrapper_hir = hir::resolve(&program(wrapper)).unwrap();
    let template = forged_wrapper_hir.function_templates.first_mut().unwrap();
    let ResolvedExprKind::Block { tail, .. } = &mut template.body.kind else {
        panic!()
    };
    let ResolvedExprKind::Call { callee, .. } = &mut tail.kind else {
        panic!()
    };
    *callee = hir::DeclarationId::new("core.box.get");
    assert_eq!(
        hir::validate(&forged_wrapper_hir).unwrap_err().code,
        "SPX-H006"
    );

    let mut forged_cleanup = hir::resolve(&program(SOURCE)).unwrap();
    let main = forged_cleanup
        .functions
        .iter_mut()
        .find(|function| function.name == "main")
        .unwrap();
    let slot = main
        .cleanup_plan
        .slots
        .iter_mut()
        .find(|slot| {
            matches!(&slot.field_liveness_shape, semaprax::cleanup::FieldLivenessShape::Leaf { lifecycle, .. } if lifecycle.as_str() == "core.box.drop")
        })
        .unwrap();
    let semaprax::cleanup::FieldLivenessShape::Leaf { lifecycle, .. } =
        &mut slot.field_liveness_shape
    else {
        panic!()
    };
    *lifecycle = hir::DeclarationId::new("core.bytes.drop");
    assert_eq!(hir::validate(&forged_cleanup).unwrap_err().code, "SPX-H006");
}

/// An `if` that yields a `Box` or an `Iter` hands the selected branch to the
/// slot of the `if`, as it does for a `Vec`: as a tail value, a `let`
/// initialiser and a call argument.
#[test]
fn an_if_yields_a_box_or_an_iterator_natively() {
    const OWNERS: &str = r#"module test.owner_if;

@id("o.boxed")
fn boxed(n: i64) -> Box<i64>
{
    if n > 4 { { let t = n + 1; box_new<i64>(t) } } else { box_new<i64>(7) }
}

@id("o.steps")
fn steps(n: i64) -> Iter<i64>
{
    if n > 4 { vec_into_iter<i64>(vec_of<i64>(n, 1)) } else { vec_into_iter<i64>(vec_of<i64>(9)) }
}

@id("o.open")
fn open(v: own Box<i64>) -> i64
{
    box_into_inner<i64>(v)
}

@id("o.first")
fn first(v: own Iter<i64>) -> i64
{
    match own iter_next<i64>(v) { IterStep::Done {} => 0, IterStep::Yield { item, rest } => item, }
}

@id("o.argument")
fn argument(n: i64) -> i64
{
    open(if n > 4 { box_new<i64>(2) } else { box_new<i64>(3) })
}

@id("app.main")
fn main() -> i64
{
    let held = if argument(1) > 2 { box_new<i64>(5) } else { box_new<i64>(6) };
    argument(8) * 1000000 + open(held) * 100000 + open(boxed(8)) * 1000 + open(boxed(1)) * 100 + first(steps(6)) * 10 + first(steps(2))
}
"#;
    let interpreted = crate::probes::run_cli(OWNERS, "owner-if", false);
    assert!(
        interpreted.status.success(),
        "{}",
        String::from_utf8_lossy(&interpreted.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&interpreted.stdout).trim(),
        "2509769"
    );
    if crate::backend_tools::command_available("clang") {
        let (success, stdout, stderr) = crate::probes::native_cli(OWNERS, "owner-if");
        assert!(success, "{stderr}");
        assert_eq!(stdout, "2509769");
    }
}
