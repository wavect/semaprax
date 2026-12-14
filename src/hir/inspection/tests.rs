//! Read-only inspection queries over resolved HIR.
//!
//! These pin the call-graph projections agent tooling reads (`semaprax
//! context`, workspace impact, project candidate movement) rather than the
//! resolver that produces them: which expressions are searched for calls, the
//! order the answers arrive in, and that repeated runs agree.

use std::path::Path;

use super::*;

/// Source order is deliberately not alphabetical order: `zed` is declared
/// first and `alpha` third, so an answer sorted by name is distinguishable
/// from an answer in authored order.
const CALLS: &str = r#"
module test.hir_inspection_calls;

@id("app.zed")
fn zed(value: i64) -> i64
{
    value + 1
}

@id("app.beta")
fn beta(value: i64) -> i64
{
    zed(value)
}

@id("app.alpha")
fn alpha(value: i64) -> i64
    requires zed(value) > 0
    ensures result > 0
{
    beta(value) + zed(value)
}

@id("app.main")
fn main() -> i64
{
    alpha(1)
}
"#;

fn resolved(source: &str, path: &str) -> ResolvedProgram {
    let ast = crate::parse(source, Path::new(path)).expect("fixture parses");
    resolve(&ast).expect("fixture resolves")
}

fn site_pairs(program: &ResolvedProgram) -> Vec<(String, String)> {
    workspace_call_sites(program)
        .into_iter()
        .map(|(owner, _, callee)| (owner.as_str().to_owned(), callee.as_str().to_owned()))
        .collect()
}

fn edge_pairs(program: &ResolvedProgram) -> Vec<(String, String)> {
    workspace_call_edges(program)
        .into_iter()
        .map(|(caller, callee)| (caller.as_str().to_owned(), callee.as_str().to_owned()))
        .collect()
}

#[test]
fn call_edges_cover_requires_body_and_ensures_and_deduplicate() {
    let program = resolved(CALLS, "hir-inspection-calls.spx");
    // `alpha` reaches `zed` from both its `requires` clause and its body, and
    // the edge set collapses that to one relationship. Dropping either the
    // `requires` or the `ensures` chain from the walk would silently shrink
    // this set for contract-only callees.
    assert_eq!(
        edge_pairs(&program),
        vec![
            ("app.alpha".to_owned(), "app.beta".to_owned()),
            ("app.alpha".to_owned(), "app.zed".to_owned()),
            ("app.beta".to_owned(), "app.zed".to_owned()),
            ("app.main".to_owned(), "app.alpha".to_owned()),
        ]
    );
}

#[test]
fn call_sites_keep_authored_order_and_repeat_one_callee_per_site() {
    let program = resolved(CALLS, "hir-inspection-calls.spx");
    // Owners appear in declaration order (`beta`, `alpha`, `main`), which is
    // not alphabetical order (`alpha`, `beta`, `main`). Within `alpha` the
    // `requires` clause precedes the body, and the body's binary operands are
    // visited left to right, so `beta` precedes the second `zed`.
    assert_eq!(
        site_pairs(&program),
        vec![
            ("app.beta".to_owned(), "app.zed".to_owned()),
            ("app.alpha".to_owned(), "app.zed".to_owned()),
            ("app.alpha".to_owned(), "app.beta".to_owned()),
            ("app.alpha".to_owned(), "app.zed".to_owned()),
            ("app.main".to_owned(), "app.alpha".to_owned()),
        ]
    );
}

#[test]
fn call_site_visitor_stops_at_the_first_callback_failure() {
    let program = resolved(CALLS, "hir-inspection-call-refusal.spx");
    let mut observed = Vec::new();
    let error = visit_workspace_call_sites(&program, &mut |owner, _, target| {
        observed.push((owner.as_str().to_owned(), target.as_str().to_owned()));
        if observed.len() == 2 {
            Err("refused call-site storage")
        } else {
            Ok(())
        }
    })
    .unwrap_err();
    assert_eq!(error, "refused call-site storage");
    assert_eq!(
        observed,
        vec![
            ("app.beta".to_owned(), "app.zed".to_owned()),
            ("app.alpha".to_owned(), "app.zed".to_owned()),
        ]
    );
}

#[test]
fn every_call_site_carries_a_distinct_expression_identity() {
    let program = resolved(CALLS, "hir-inspection-calls.spx");
    let sites = workspace_call_sites(&program);
    let identities = sites
        .iter()
        .map(|(_, expression, _)| expression.clone())
        .collect::<BTreeSet<_>>();
    // `alpha` calls `zed` twice. Both sites must be addressable separately or
    // a workspace projection keyed by call-site identity loses one of them.
    assert_eq!(identities.len(), sites.len());
    assert!(identities.iter().all(|identity| !identity.is_empty()));
}

#[test]
fn call_projections_are_identical_across_repeated_resolutions() {
    let first = resolved(CALLS, "hir-inspection-calls.spx");
    let second = resolved(CALLS, "hir-inspection-calls.spx");
    assert_eq!(workspace_call_sites(&first), workspace_call_sites(&second));
    assert_eq!(workspace_call_edges(&first), workspace_call_edges(&second));
    // The same program queried twice must also answer identically.
    assert_eq!(workspace_call_sites(&first), workspace_call_sites(&first));
}

#[test]
fn call_sites_include_generic_templates_while_call_edges_do_not() {
    let source = r#"
module test.hir_inspection_generics;

@id("app.helper")
fn helper(value: i64) -> i64
{
    value + 1
}

@id("app.identity")
fn identity<T>(value: T) -> T
{
    let _ = helper(1);
    value
}

@id("app.main")
fn main() -> i64
{
    identity<i64>(4)
}
"#;
    let program = resolved(source, "hir-inspection-generics.spx");
    assert!(!program.function_templates.is_empty(), "template resolved");

    // `workspace_call_sites` walks templates, so the template body's call to
    // `helper` is reported against the template identity.
    assert!(site_pairs(&program).contains(&("app.identity".to_owned(), "app.helper".to_owned())));
    // `workspace_call_edges` walks concrete functions only. A caller that
    // relies on it to reach template-internal callees would be wrong, so this
    // asymmetry is pinned rather than assumed.
    assert_eq!(
        edge_pairs(&program),
        vec![("app.main".to_owned(), "app.identity".to_owned())]
    );
}

#[test]
fn visiting_calls_reports_the_instance_and_type_arguments_of_a_generic_call() {
    let source = r#"
module test.hir_inspection_instances;

@id("app.identity")
fn identity<T>(value: T) -> T
{
    value
}

@id("app.main")
fn main() -> i64
{
    if identity<bool>(true) { identity<i64>(4) } else { 0 }
}
"#;
    let program = resolved(source, "hir-inspection-instances.spx");
    let main = program
        .functions
        .iter()
        .find(|function| function.id.as_str() == "app.main")
        .expect("entry point resolved");
    let mut observed = Vec::new();
    visit_resolved_calls(&main.body, &mut |callee, instance, type_arguments| {
        observed.push((
            callee.as_str().to_owned(),
            instance.map(|instance| instance.as_str().to_owned()),
            type_arguments.to_vec(),
        ));
    });
    // The condition is visited before either branch, and each call carries the
    // instance identity the backends dispatch on. Losing `instance` here would
    // make two distinct specializations look like one callee.
    assert_eq!(observed.len(), 2);
    assert_eq!(observed[0].0, "app.identity");
    assert_eq!(observed[0].2, vec![ResolvedType::Bool]);
    assert_eq!(observed[1].2, vec![ResolvedType::I64]);
    assert!(observed[0].1.is_some());
    assert_ne!(observed[0].1, observed[1].1);
}

/// `positive` is reachable only from a match guard and `tagged` only from the
/// guarded arm's value, so a walk that skips guards loses `positive` entirely
/// while still reporting `tagged`.
const GUARDS: &str = r#"
module test.hir_inspection_guards;

@id("app.positive")
fn positive(value: i64) -> bool
{
    value > 0
}

@id("app.tagged")
fn tagged(value: i64) -> i64
{
    value + 1
}

@id("app.classify")
fn classify(value: i64) -> i64
{
    match value { n if positive(n) => tagged(n), _ => 0, }
}

@id("app.main")
fn main() -> i64
{
    classify(1)
}
"#;

#[test]
fn call_projections_reach_a_callee_called_only_from_a_match_guard() {
    let program = resolved(GUARDS, "hir-inspection-guards.spx");
    // Both projections must see the guard. `visit_resolved_calls` feeds
    // reachability and impact analysis, so a guard-only callee that is invisible
    // here reads as dead code and as a function no edit can affect.
    assert!(edge_pairs(&program).contains(&("app.classify".to_owned(), "app.positive".to_owned())));
    assert!(site_pairs(&program).contains(&("app.classify".to_owned(), "app.positive".to_owned())));
    assert_eq!(
        edge_pairs(&program),
        vec![
            ("app.classify".to_owned(), "app.positive".to_owned()),
            ("app.classify".to_owned(), "app.tagged".to_owned()),
            ("app.main".to_owned(), "app.classify".to_owned()),
        ]
    );
}

#[test]
fn guard_calls_precede_arm_value_calls_in_authored_order() {
    let program = resolved(GUARDS, "hir-inspection-guards.spx");
    // The guard is authored before the arm value and, under left to right
    // evaluation, runs before it, so `positive` must precede `tagged`. This is
    // the order `push_resolved_expression_children_in_authored_order` already
    // uses for the same arms.
    assert_eq!(
        site_pairs(&program),
        vec![
            ("app.classify".to_owned(), "app.positive".to_owned()),
            ("app.classify".to_owned(), "app.tagged".to_owned()),
            ("app.main".to_owned(), "app.classify".to_owned()),
        ]
    );

    let classify = program
        .functions
        .iter()
        .find(|function| function.id.as_str() == "app.classify")
        .expect("guarded function resolved");
    let mut observed = Vec::new();
    visit_resolved_calls(&classify.body, &mut |callee, _, _| {
        observed.push(callee.as_str().to_owned());
    });
    assert_eq!(
        observed,
        vec!["app.positive".to_owned(), "app.tagged".to_owned()]
    );
}

const LIFECYCLE: &str = r#"
module test.hir_inspection_lifecycle;

@id("io.file")
resource File {
    @id("io.file.drop")
    drop import "io.file.finalize";
}

@id("io.file.host")
interface FileHost
    permits { filesystem.handle.release, filesystem.audit.record }
{
    @id("io.file.finalize")
    import fn finalize(file: own File) -> unit
        effects { filesystem.handle.release, filesystem.audit.record }
        failure infallible
        consumes file always;
}

@id("app.main")
fn main() -> i64
{
    42
}
"#;

#[test]
fn lifecycle_effects_come_back_in_canonical_sorted_order() {
    let program = resolved(LIFECYCLE, "hir-inspection-lifecycle.spx");
    let file = ResolvedType::Nominal {
        declaration: DeclarationId::new("io.file"),
        arguments: Vec::new(),
    };
    let effects = resolved_lifecycle_effects(&program, &file).expect("resource has a lifecycle");
    // Declared in `handle.release, audit.record` order; reported sorted, so a
    // caller comparing two effect sets never depends on authored order.
    assert_eq!(
        effects.into_iter().collect::<Vec<_>>(),
        vec![
            "filesystem.audit.record".to_owned(),
            "filesystem.handle.release".to_owned(),
        ]
    );
}

#[test]
fn lifecycle_effects_are_empty_for_scalars_and_fail_closed_for_unknown_types() {
    let program = resolved(LIFECYCLE, "hir-inspection-lifecycle.spx");
    assert!(resolved_lifecycle_effects(&program, &ResolvedType::I64)
        .expect("scalars have no lifecycle")
        .is_empty());

    let missing = ResolvedType::Nominal {
        declaration: DeclarationId::new("io.absent"),
        arguments: Vec::new(),
    };
    // A nominal type with no declaration must be an error, never an empty
    // effect set: an empty set would read as "this value needs no authority".
    let diagnostic =
        resolved_lifecycle_effects(&program, &missing).expect_err("unknown type fails closed");
    assert_eq!(diagnostic.code, "SPX-H006");
}

#[test]
fn path_prefix_matching_is_directional() {
    assert!(path_is_prefix::<u8>(&[], &[1, 2]));
    assert!(path_is_prefix(&[1], &[1, 2]));
    assert!(path_is_prefix(&[1, 2], &[1, 2]));
    // A longer candidate is not a prefix, and a shared length with a different
    // element is not either. Both directions matter: place overlap decisions
    // are built on this predicate.
    assert!(!path_is_prefix(&[1, 2], &[1]));
    assert!(!path_is_prefix(&[2], &[1, 2]));
}

mod type_identity;

mod inline_worklists;

#[test]
fn closure_site_visitors_pay_for_only_the_spelling_and_share_retained_backing() {
    use crate::test_allocation_observer::measure;
    let program = resolved(
        r#"
module test.closure_calls;
@id("twice") fn twice(value:i64)->i64 { value + value }
@id("app.main") fn main()->i64 {
    let callback=fn(x:i64)->i64 { twice(x)+twice(x) };
    callback(1)
}
"#,
        "closure-calls.spx",
    );
    let site = crate::hir::closure::inventory(&program)[0];
    let expected = crate::hir::closure::closure_id(&site.id);
    let (_, spelling) = measure(|| drop(crate::hir::closure::identity_text(&site.id)));
    let mut seen = 0;
    let (result, observed) = measure(|| {
        visit_workspace_call_sites(&program, &mut |owner, _, target| {
            assert_eq!(owner.as_str(), expected.as_str());
            assert_eq!(target.as_str(), "twice");
            seen += 1;
            Ok::<(), ()>(())
        })
    });
    result.unwrap();
    assert_eq!(seen, 2);
    assert_eq!(observed, spelling);
    let sites = workspace_call_sites(&program);
    assert_eq!(sites.len(), 2);
    assert_eq!(sites[0].0, expected);
    assert_eq!(sites[1].0, expected);
    assert!(std::ptr::eq(sites[0].0.as_str(), sites[1].0.as_str()));
}
