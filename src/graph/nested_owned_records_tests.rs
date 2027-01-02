use super::nested_owned::{
    graph_schema_includes_loans, graph_schema_includes_modern_composite_facts,
    graph_schema_includes_projected_provenance, reject_nested_native_flags,
};
use std::path::Path;

const DESTRUCTURE_SOURCE: &str = r#"
module test.graph_nested_destructure;
@id("graph.leaf") record Leaf { @id("graph.leaf.payload") payload: Bytes, }
@id("graph.outer") record Outer { @id("graph.outer.leaf") leaf: Leaf, }
@id("graph.take") fn take(value: own Outer) -> i64 {
  match own value { Outer { leaf: Leaf { payload } } => 0, }
}
@id("app.main") fn main() -> i64 { 0 }
"#;

fn destructure_program(source: &str) -> crate::hir::ResolvedProgram {
    crate::hir::resolve(
        &crate::parse(source, Path::new("graph-nested-destructure.spx"))
            .expect("nested destructure source parses"),
    )
    .expect("nested destructure source resolves")
}

#[test]
fn nested_cleanup_versions_are_closed_and_legacy_selection_is_unchanged() {
    assert!(reject_nested_native_flags(false, false).is_ok());
    assert!(reject_nested_native_flags(false, true).is_ok());
    assert!(reject_nested_native_flags(true, false).is_ok());
    assert!(reject_nested_native_flags(true, true).is_err());

    for schema in [
        "semaprax.graph.v26",
        "semaprax.graph.v27",
        "semaprax.graph.v28",
        "semaprax.graph.v29",
        "semaprax.graph.v30",
        "semaprax.graph.v31",
        "semaprax.graph.v32",
        "semaprax.graph.v33",
    ] {
        assert!(graph_schema_includes_modern_composite_facts(schema));
    }
    assert!(!graph_schema_includes_loans("semaprax.graph.v26"));
    assert!(graph_schema_includes_loans("semaprax.graph.v27"));
    assert!(!graph_schema_includes_loans("semaprax.graph.v28"));
    assert!(graph_schema_includes_loans("semaprax.graph.v29"));
    assert!(!graph_schema_includes_loans("semaprax.graph.v30"));
    assert!(graph_schema_includes_loans("semaprax.graph.v31"));
    assert!(graph_schema_includes_loans("semaprax.graph.v32"));
    assert!(graph_schema_includes_loans("semaprax.graph.v33"));
    assert!(!graph_schema_includes_projected_provenance(
        "semaprax.graph.v26"
    ));
    assert!(graph_schema_includes_projected_provenance(
        "semaprax.graph.v27"
    ));
    assert!(!graph_schema_includes_projected_provenance(
        "semaprax.graph.v28"
    ));
    assert!(graph_schema_includes_projected_provenance(
        "semaprax.graph.v29"
    ));
    assert!(!graph_schema_includes_projected_provenance(
        "semaprax.graph.v30"
    ));
    assert!(graph_schema_includes_projected_provenance(
        "semaprax.graph.v31"
    ));
    assert!(!graph_schema_includes_projected_provenance(
        "semaprax.graph.v32"
    ));
    assert!(graph_schema_includes_projected_provenance(
        "semaprax.graph.v33"
    ));
    assert!(graph_schema_includes_modern_composite_facts(
        "semaprax.graph.v71"
    ));
    assert!(graph_schema_includes_loans("semaprax.graph.v71"));
    assert!(graph_schema_includes_projected_provenance(
        "semaprax.graph.v71"
    ));
    assert!(graph_schema_includes_modern_composite_facts(
        "semaprax.graph.v81"
    ));
    assert!(graph_schema_includes_loans("semaprax.graph.v81"));
    assert!(graph_schema_includes_projected_provenance(
        "semaprax.graph.v81"
    ));
    assert!(graph_schema_includes_modern_composite_facts(
        "semaprax.graph.v83"
    ));
    assert!(graph_schema_includes_loans("semaprax.graph.v83"));
    assert!(graph_schema_includes_projected_provenance(
        "semaprax.graph.v83"
    ));
    for schema in [
        "semaprax.graph.v082",
        "semaprax.graph.v83 ",
        "semaprax.graph.v83+v81",
        "semaprax.graph.v081",
        "semaprax.graph.v81 ",
        "semaprax.graph.v81+v80",
        "semaprax.graph.v25",
        "semaprax.graph.v30 ",
        "semaprax.graph.v27 ",
    ] {
        assert!(!graph_schema_includes_modern_composite_facts(schema));
        assert!(!graph_schema_includes_loans(schema));
        assert!(!graph_schema_includes_projected_provenance(schema));
    }
}

#[test]
fn v28_and_v29_are_selected_only_for_exact_nested_destructure_compositions() {
    let plain = destructure_program(DESTRUCTURE_SOURCE);
    assert_eq!(super::graph_schema(&plain).unwrap(), "semaprax.graph.v28");
    let json = super::to_hir_json(&plain, "sha256:test").unwrap();
    assert!(json.contains("\"schema\":\"semaprax.graph.v28\""));
    assert!(json.contains("\"field\":\"graph.outer.leaf\""));
    assert!(json.contains("\"field\":\"graph.leaf.payload\""));

    let with_loan = DESTRUCTURE_SOURCE.replace(
        "@id(\"app.main\")",
        r#"@id("graph.inspect") fn inspect(value: own Outer) -> usize {
  let view = bytes_as_slice(value.leaf.payload);
  byte_len(view)
}
@id("app.main")"#,
    );
    let mut with_loan = destructure_program(&with_loan);
    assert_eq!(
        super::graph_schema(&with_loan).unwrap(),
        "semaprax.graph.v29"
    );
    let json = super::to_hir_json(&with_loan, "sha256:test").unwrap();
    assert!(json.contains("\"schema\":\"semaprax.graph.v29\""));
    assert!(json.contains("graph.outer.leaf"));
    assert!(json.contains("graph.leaf.payload"));

    for function in &mut with_loan.functions {
        for loan in &mut function.loan_plan.loans {
            loan.origin.projections.clear();
        }
    }
    assert_eq!(
        super::graph_schema(&with_loan).unwrap_err().code,
        "SPX-G410"
    );
}

#[test]
fn one_valid_nested_loan_cannot_mask_an_invalid_sibling_loan() {
    let source = DESTRUCTURE_SOURCE.replace(
        "@id(\"app.main\")",
        r#"@id("graph.inspect") fn inspect(value: own Outer) -> usize {
  let view = bytes_as_slice(value.leaf.payload);
  byte_len(view)
}
@id("app.main")"#,
    );
    let program = destructure_program(&source);
    assert_eq!(super::graph_schema(&program).unwrap(), "semaprax.graph.v29");
    assert_eq!(
        super::graph_schema_from_parts_and_instances(
            &program.interfaces,
            &program.types,
            &program.functions,
            &program.function_templates,
            &program.function_instances,
        )
        .unwrap(),
        "semaprax.graph.v29"
    );

    let inspect = program
        .functions
        .iter()
        .position(|function| function.id.as_str() == "graph.inspect")
        .expect("loan-bearing fixture function exists");
    let valid = program.functions[inspect].loan_plan.loans[0].clone();

    let mut short = program.clone();
    let mut invalid = valid.clone();
    invalid.origin.projections.clear();
    short.functions[inspect].loan_plan.loans.push(invalid);
    assert_eq!(super::graph_schema(&short).unwrap_err().code, "SPX-G410");
    assert_eq!(
        super::graph_schema_from_parts_and_instances(
            &short.interfaces,
            &short.types,
            &short.functions,
            &short.function_templates,
            &short.function_instances,
        )
        .unwrap_err()
        .code,
        "SPX-G410"
    );

    let mut foreign = program;
    let mut invalid = valid;
    invalid.origin.root = foreign.functions[inspect].result_id.clone();
    foreign.functions[inspect].loan_plan.loans.push(invalid);
    assert_eq!(super::graph_schema(&foreign).unwrap_err().code, "SPX-G410");
    assert_eq!(
        super::graph_schema_from_parts_and_instances(
            &foreign.interfaces,
            &foreign.types,
            &foreign.functions,
            &foreign.function_templates,
            &foreign.function_instances,
        )
        .unwrap_err()
        .code,
        "SPX-G410"
    );

    let two_roots = r#"
module test.graph_nested_two_roots;
@id("graph.two.leaf") record Leaf { @id("graph.two.leaf.payload") payload: Bytes, }
@id("graph.two.pair") record Pair {
  @id("graph.two.pair.left") left: Leaf,
  @id("graph.two.pair.right") right: Leaf,
}
@id("graph.two.take") fn take(value: own Pair) -> i64 {
  match own value {
    Pair { left: Leaf { payload: left }, right: Leaf { payload: right } } => 0,
  }
}
@id("graph.two.inspect") fn inspect(value: own Pair) -> usize {
  let view = bytes_as_slice(value.left.payload);
  byte_len(view)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let mut two_roots = destructure_program(two_roots);
    assert_eq!(
        super::graph_schema(&two_roots).unwrap(),
        "semaprax.graph.v29"
    );
    let inspect = two_roots
        .functions
        .iter()
        .position(|function| function.id.as_str() == "graph.two.inspect")
        .expect("two-root loan-bearing fixture function exists");
    let mut unattached = two_roots.functions[inspect].loan_plan.loans[0].clone();
    unattached.id = crate::loan_plan::LoanId(1);
    unattached.origin.projections[0] =
        crate::hir::PlaceProjection::Field(crate::hir::DeclarationId::new("graph.two.pair.right"));
    two_roots.functions[inspect]
        .loan_plan
        .loans
        .push(unattached);
    assert_eq!(
        super::graph_schema(&two_roots).unwrap_err().code,
        "SPX-G410",
        "a valid loan must not authenticate a structurally valid but unattached sibling",
    );
    assert_eq!(
        super::graph_schema_from_parts_and_instances(
            &two_roots.interfaces,
            &two_roots.types,
            &two_roots.functions,
            &two_roots.function_templates,
            &two_roots.function_instances,
        )
        .unwrap(),
        "semaprax.graph.v29",
        "the parts-only classifier is limited to exact structural evidence",
    );
}

#[test]
fn native_v25_cannot_mask_v28_or_v29() {
    let mut program = destructure_program(DESTRUCTURE_SOURCE);
    let native = crate::hir::resolve(
        &crate::parse(
            r#"module test.native;
@id("native.host") interface Host permits {} {
  @id("native.ping") import rust fn ping(value:i64)->i64 effects {} failure infallible;
}
@id("app.main") fn main()->i64 {0}"#,
            Path::new("graph-nested-destructure-native.spx"),
        )
        .unwrap(),
    )
    .unwrap();
    program.interfaces = native.interfaces;
    assert_eq!(super::graph_schema(&program).unwrap_err().code, "SPX-G410");
}

#[test]
fn nested_update_selects_v30_or_universally_authenticated_v31() {
    let source = r#"
module test.graph_nested_update;
@id("update.leaf") record Leaf { @id("update.leaf.payload") payload: Bytes, }
@id("update.pair") record Pair {
  @id("update.pair.left") left: Leaf,
  @id("update.pair.right") right: Leaf,
}

@id("update.apply") fn apply(value: own Pair, replacement: own Leaf) -> Pair {
  value with { left: replacement }
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let plain = destructure_program(source);
    assert_eq!(super::graph_schema(&plain).unwrap(), "semaprax.graph.v30");
    let with_loan = source.replace(
        "@id(\"app.main\")",
        r#"@id("update.inspect") fn inspect(value: own Pair) -> usize {
  let view = bytes_as_slice(value.right.payload);
  byte_len(view)
}
@id("app.main")"#,
    );
    let mut with_loan = destructure_program(&with_loan);
    assert_eq!(
        super::graph_schema(&with_loan).unwrap(),
        "semaprax.graph.v31"
    );
    let function = with_loan
        .functions
        .iter_mut()
        .find(|function| function.id.as_str() == "update.inspect")
        .expect("loan-bearing update companion exists");
    let mut invalid = function.loan_plan.loans[0].clone();
    invalid.origin.projections.clear();
    function.loan_plan.loans.push(invalid);
    assert_eq!(
        super::graph_schema(&with_loan).unwrap_err().code,
        "SPX-G410"
    );
}

#[test]
fn iterator_v10_does_not_bypass_nested_update_loan_authentication() {
    let source = r#"
module test.graph_iterator_nested_update;
@id("iter.update.leaf") record Leaf { @id("iter.update.leaf.payload") payload: Bytes, }
@id("iter.update.pair") record Pair {
  @id("iter.update.pair.left") left: Leaf,
  @id("iter.update.pair.right") right: Leaf,
}
@id("iter.update.apply") fn apply(value: own Pair, replacement: own Leaf) -> Pair {
  let unused = vec_into_iter<i64>(vec_with_capacity<i64>(0usize));
  value with { left: replacement }
}
@id("iter.update.inspect") fn inspect(value: own Pair) -> usize {
  let unused = vec_into_iter<i64>(vec_with_capacity<i64>(0usize));
  let view = bytes_as_slice(value.right.payload);
  byte_len(view)
}
@id("iter.update.consume") fn consume(values: own Vec<i64>) -> i64 {
  let step = iter_next<i64>(vec_into_iter<i64>(values));
  match own step { IterStep::Done{} => 0, IterStep::Yield{item,rest} => item, }
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let mut program = destructure_program(source);
    assert!(program.functions.iter().any(
        |function| function.cleanup_plan.schema == crate::cleanup_plan::CLEANUP_PLAN_SCHEMA_V10
    ));
    assert_eq!(super::graph_schema(&program).unwrap(), "semaprax.graph.v38");
    assert_eq!(
        super::graph_schema_from_parts_and_instances(
            &program.interfaces,
            &program.types,
            &program.functions,
            &program.function_templates,
            &program.function_instances,
        )
        .unwrap(),
        "semaprax.graph.v38"
    );
    let inspect = program
        .functions
        .iter_mut()
        .find(|function| function.id.as_str() == "iter.update.inspect")
        .expect("nested loan-bearing companion exists");
    inspect.loan_plan.loans[0].origin.projections.clear();
    assert_eq!(super::graph_schema(&program).unwrap_err().code, "SPX-G410");
    assert_eq!(
        super::graph_schema_from_parts_and_instances(
            &program.interfaces,
            &program.types,
            &program.functions,
            &program.function_templates,
            &program.function_instances,
        )
        .unwrap_err()
        .code,
        "SPX-G410"
    );
}

#[test]
fn direct_helper_requires_complete_retained_non_native_functions() {
    use super::nested_owned::nested_cleanup_graph_schema as select;
    let source = include_str!("../../scripts/verification_audit/ownership/flat_helper.spx");
    let ast = crate::check(source, Path::new("flat_helper.spx")).unwrap();
    let program = crate::hir::resolve(&ast).unwrap();
    let functions = &program.functions;
    let detached = functions.clone();
    assert_eq!(
        select(Some(&program), functions.iter(), false, false).unwrap(),
        Some("semaprax.graph.v87")
    );
    for refused in [
        select(None, functions.iter(), false, false),
        select(Some(&program), detached.iter(), false, false),
        select(
            Some(&program),
            functions.iter().filter(|f| f.id.as_str() != "app.main"),
            false,
            false,
        ),
        select(Some(&program), functions.iter(), true, false),
    ] {
        assert_eq!(refused.unwrap_err().code, "SPX-G410");
    }
}

#[test]
fn iterator_prelude_presence_keeps_legacy_parts_graph_schema() {
    let program =
        destructure_program("module test.iterator_unused; @id(\"app.main\") fn main()->i64{7}");
    let expected = super::graph_schema(&program).unwrap();
    assert_ne!(expected, "semaprax.graph.v38");
    assert_eq!(
        super::graph_schema_from_parts_and_instances(
            &program.interfaces,
            &program.types,
            &program.functions,
            &program.function_templates,
            &program.function_instances,
        )
        .unwrap(),
        expected
    );
}

#[test]
fn local_done_constructor_selects_v7_and_v38_without_iterator_operations() {
    let source = r#"
module test.iterator_local_done;
@id("app.main") fn main()->i64 {
  let step=IterStep<i64>::Done{};
  match own step {
    IterStep::Done{}=>0,
    IterStep::Yield{item,rest}=>item,
  }
}
"#;
    let parsed = crate::parse(source, Path::new("iterator-local-done.spx"))
        .expect("local Done fixture parses");
    assert_eq!(
        crate::prelude::selected_for_program(&parsed).0,
        crate::prelude::SCHEMA_V7
    );
    let checked = crate::check(source, Path::new("iterator-local-done.spx"))
        .expect("local Done fixture checks");
    let program = crate::hir::resolve(&checked).expect("local Done fixture resolves");
    assert!(super::prelude_binding::uses_iterator(&program));
    assert_eq!(
        super::prelude_binding::schema(&program),
        crate::prelude::SCHEMA_V7
    );
    assert_eq!(super::graph_schema(&program).unwrap(), "semaprax.graph.v38");
    assert_eq!(
        super::graph_schema_from_parts_and_instances(
            &program.interfaces,
            &program.types,
            &program.functions,
            &program.function_templates,
            &program.function_instances,
        )
        .unwrap(),
        "semaprax.graph.v38"
    );
}

#[test]
fn generic_iterator_helpers_retain_instances_and_v10_cleanup() {
    let source = r#"
module test.generic_iterator_helpers;
@id("iter.start") fn start<T>(values:own Vec<T>)->Iter<T>{vec_into_iter<T>(values)}
@id("iter.advance") fn advance<T>(values:own Iter<T>)->IterStep<T>{iter_next<T>(values)}
@id("iter.first") fn first<T>(values:own Vec<T>)->IterStep<T>{advance<T>(start<T>(values))}
@id("iter.rebuild") fn rebuild<T>(step:own IterStep<T>)->IterStep<T>{
  match own step {
    IterStep::Done{}=>IterStep<T>::Done{},
    IterStep::Yield{item,rest}=>IterStep<T>::Yield{item:item,rest:rest},
  }
}
@id("iter.project") fn project<T>(step:own IterStep<T>, fallback:T, callback:fn(T)->T)->T {
    match own step { IterStep::Done{}=>fallback, IterStep::Yield{item,rest}=>callback(item), }
}
@id("app.main") fn main()->i64{
  let values=vec_push<i64>(vec_with_capacity<i64>(1usize),7);
  let step=rebuild<i64>(first<i64>(values));
  let replacement=11;
  let callback=fn(value:i64)->i64{replacement};
  project<i64>(step,0,callback)
}
"#;
    let checked = crate::check(source, Path::new("generic-iterator-helpers.spx")).unwrap();
    let resolved = crate::hir::resolve(&checked).unwrap();
    assert_eq!(
        super::graph_schema(&resolved).unwrap(),
        "semaprax.graph.v38"
    );
    let mut forged_hir = resolved.clone();
    let template = forged_hir
        .function_templates
        .iter_mut()
        .find(|template| template.id.as_str() == "iter.advance")
        .unwrap();
    let crate::hir::ResolvedType::Nominal { arguments, .. } = &mut template.params[0].ty else {
        panic!("iterator parameter must retain its nominal type");
    };
    arguments[0] = crate::hir::ResolvedType::TypeParameter {
        owner: crate::hir::DeclarationId::new("iter.start"),
        index: 0,
    };
    assert!(crate::hir::validate(&forged_hir).is_err());
    let graph = crate::graph::to_json(&checked).unwrap();
    crate::graph::verify_json(&checked, &graph).unwrap();
    let wire: serde_json::Value = serde_json::from_str(&graph).unwrap();
    let instances = wire["generic_instance_ownership"].as_array().unwrap();
    assert_eq!(instances.len(), 5);
    assert_eq!(wire["closure_definitions"].as_array().unwrap().len(), 1);
    assert!(instances
        .iter()
        .all(|instance| instance["cleanup_plan_schema"]
            == crate::cleanup_plan::CLEANUP_PLAN_SCHEMA_V10));
    let mut forged = wire.clone();
    forged["generic_instance_ownership"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert!(crate::graph::verify_json(&checked, &forged.to_string()).is_err());
    let mut forged = wire;
    forged["generic_instance_ownership"][0]["concrete_instance"] = "forged-instance".into();
    assert!(crate::graph::verify_json(&checked, &forged.to_string()).is_err());
}
