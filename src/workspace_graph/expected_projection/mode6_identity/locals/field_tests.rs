use super::super::super::{
    borrowed_leaf, dependency_identity_max, shared_local_callees::modular_pair::selected_estimates,
};
use super::super::{discount, discounts};
use crate::ast::{Expr, ExprKind, Program, UnaryOp};
use crate::bounded_output::{reserve_active_required, set_active_floor, with_limit_usage_refusal};
use crate::hir::{self, PlaceProjection, ResolvedExprKind, ResolvedStatement};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::{index_authored, synthetic_program, HIR_IDENTITY_COPY_FACTOR};

const SOURCE: &str = r#"module projections;
@id("r") record Row { @id("k") key:i64, }
@id("read") fn read(item:Row)->i64 { item.key }
@id("main") fn main()->i64 {
    let a=Row{key:1};
    let b=Row{key:2};
    a.key+b.key
}"#;

// Disable just the new layout proof by substituting the same type from
// another owner. Leave the actual function index, aliases, view and scalar
// proofs intact, including in the real generated response.
fn compare(program: &Program, expected: usize, forecasts: bool) {
    let programs = std::slice::from_ref(program);
    let copies = [program.clone()];
    let index = index_authored(programs).unwrap();
    let mut previous = index_authored(programs).unwrap();
    for ty in &copies[0].types {
        previous.get_mut(ty.stable_id.as_str()).unwrap().ty = Some(ty);
    }
    for imports in [false, true] {
        let (old, text) = discounts(program, &previous, programs, imports).unwrap();
        assert_eq!(
            discounts(program, &index, programs, imports).unwrap(),
            (old + expected, text)
        );
    }
    if forecasts {
        let maximum = dependency_identity_max(program, &index, programs).unwrap();
        let estimates = |authored| {
            let (full, retained) =
                selected_estimates(program, authored, programs, Some(maximum), 6, true, None)
                    .unwrap();
            [full, retained]
        };
        for (old, new) in estimates(&previous).into_iter().zip(estimates(&index)) {
            let delta = expected * maximum * HIR_IDENTITY_COPY_FACTOR;
            assert_eq!(old.synthetic_ast, new.synthetic_ast);
            assert_eq!(old.runtime, new.runtime);
            assert_eq!(old.transient_import_clone, new.transient_import_clone);
            assert_eq!(old.retained_hir, new.retained_hir + delta);
            assert_eq!(old.raw_clone_and_hir, new.raw_clone_and_hir + delta);
            assert_eq!(
                old.retained_clone_and_hir,
                new.retained_clone_and_hir + delta
            );
        }
    }
}

#[test]
fn direct_fields_keep_place_roots_complete_hir_and_both_estimates() {
    let program = crate::check(SOURCE, "fields.spx").unwrap();
    compare(&program, 3, true);
    let programs = std::slice::from_ref(&program);
    let index = index_authored(programs).unwrap();
    let owned = synthetic_program(&program, &index, programs).unwrap();
    let leaf = borrowed_leaf::construct(&program).unwrap();
    let resolved = hir::resolve_source(&leaf, None).unwrap().0;
    hir::validate(&resolved).unwrap();
    assert_eq!(hir::resolve(&owned).unwrap(), resolved);
    let mut fields = 0;
    for function in &resolved.functions {
        let ResolvedExprKind::Block { statements, .. } = &function.body.kind else {
            panic!("expected function block")
        };
        let mut roots: Vec<_> = function.params.iter().map(|p| &p.id).collect();
        for statement in statements {
            if let ResolvedStatement::Let { binding, .. } = statement {
                roots.push(&binding.id);
            }
        }
        hir::function_value::walk(function, |expr| {
            if let ResolvedExprKind::Place(place) = &expr.kind {
                assert!(!expr.id.as_str().is_empty());
                assert!(roots.contains(&&place.root));
                let [PlaceProjection::Field(field)] = place.projections.as_slice() else {
                    panic!("expected exactly one field")
                };
                assert_eq!(field.as_str(), "k");
                fields += 1;
            }
        });
    }
    assert_eq!(fields, 3);

    // Keep an actual missing-field error. The two valid locals still qualify.
    let bad = crate::parse(&SOURCE.replace("item.key", "item.bad"), "bad.spx").unwrap();
    compare(&bad, 2, true);
    let programs = std::slice::from_ref(&bad);
    let index = index_authored(programs).unwrap();
    let owned = synthetic_program(&bad, &index, programs).unwrap();
    let leaf = borrowed_leaf::construct(&bad).unwrap();
    let errors = hir::resolve(&owned).unwrap_err();
    assert!(!errors.is_empty());
    assert_eq!(hir::resolve_source(&leaf, None).err().unwrap(), errors);
}

#[test]
fn direct_fields_exclude_indirect_and_incomplete_witnesses() {
    let parse = |function: &str| {
        crate::parse(
            &format!(
                r#"module p; @id("r") record Row {{ @id("k") key:i64, }}
@id("o") record Outer {{ @id("inner") inner:Row, }}
@id("f") fn {function}"#
            ),
            "p.spx",
        )
        .unwrap()
    };
    for function in [
        "f(x:Outer)->i64{x.inner.key}",
        "f(x:Unknown)->i64{x.key}",
        "f(x:Row)->i64{x.missing}",
        "f(x:Row)->i64{let x=Row{key:3};x.key}",
        "f(x:Row)->i64{let other=fn()->i64{1};x.key}",
        "f<T>(x:Row,y:T)->i64{x.key}",
        "f(n:i64,x:Row)->i64{x.key}",
        "f()->i64{let n=x.key;let x=Row{key:1};n}",
        "f()->i64{let n={let x=Row{key:1};0};x.key}",
        "f()->i64{let x=Row{key:1};let x=Row{key:2};x.key}",
        "f(xs:borrow Vec<Row>)->i64{for borrow x in xs {let n=x.key;0} 0}",
        "f(x:Row)->i64{match x { y => y.key, }}",
        "f(x:Row)->i64{x.key+other.method()}",
    ] {
        compare(&parse(function), 0, false);
    }
    let mut duplicate = parse("f(x:Row)->i64{x.key}");
    let params = &mut duplicate.functions[0].params;
    params.push(params[0].clone());
    compare(&duplicate, 0, false);
    let imported = crate::parse(
        r#"module p; use type @id("r") from owner as Row;
@id("f") fn f(x:Row)->i64{x.key}"#,
        "imported.spx",
    )
    .unwrap();
    let owner = crate::parse(
        r#"module owner; @id("r") record Row {@id("k") key:i64,}
@id("a") fn anchor()->i64{0}"#,
        "owner.spx",
    )
    .unwrap();
    let programs = [owner, imported];
    let index = index_authored(&programs).unwrap();
    for imports in [false, true] {
        assert_eq!(
            discounts(&programs[1], &index, &programs, imports).unwrap(),
            (0, 0)
        );
    }
    let mut deep = parse("f(x:Row)->i64{x.key}");
    let f = &mut deep.functions[0];
    let mut expr = Expr {
        kind: ExprKind::Bool(true),
        span: f.span,
    };
    for _ in 0..129 {
        expr = Expr {
            kind: ExprKind::Unary {
                op: UnaryOp::Not,
                value: Box::new(expr),
            },
            span: f.span,
        };
    }
    f.ensures.push(expr);
    compare(&deep, 0, false);
}

#[test]
fn direct_fields_prepaid_scratch_short_floor_sticky_and_drop() {
    let programs = [crate::parse(SOURCE, "fields.spx").unwrap()];
    let program = &programs[0];
    let index = index_authored(&programs).unwrap();
    for imports in [false, true] {
        let (old, failed, backing, _) =
            with_limit_usage_refusal(usize::MAX, || discount(program, &index, imports).unwrap());
        assert!(!failed && backing > 0);
        // Three type witnesses and three fields. No directory growth.
        let paid = backing + 6 * 512;
        for (limit, floor) in [(paid, 0), (paid - 1, 0), (0, 0), (paid, 1), (paid + 1, 1)] {
            let ((result, heap), refused, used, first) = with_limit_usage_refusal(limit, || {
                assert!(set_active_floor(floor));
                measure(|| {
                    let result = discounts(program, &index, &programs, imports)
                        .map_err(|errors| errors[0].code);
                    if result.is_err() {
                        assert!(!reserve_active_required(0));
                    }
                    result
                })
            });
            assert!(!heap.invalid && heap.live == 0);
            assert_eq!(heap.allocated, heap.freed);
            if limit - floor >= paid {
                assert_eq!(result, Ok((old + 3, 0)));
                assert_eq!(used, paid);
                assert_eq!(heap.allocated, backing);
                assert!(!refused && first.is_none());
            } else {
                assert_eq!(result, Err("SPX-G171"));
                assert!(refused);
                assert_eq!(first.unwrap().floor, floor);
            }
        }
    }
}

#[test]
fn direct_fields_count_the_generated_shiftsim_response_once() {
    let source =
        include_str!("../../../../../examples/shiftsim-typed-record-successor/src/response.spx");
    let mut program = crate::parse(source, "response.spx").unwrap();
    let profile = crate::project::JsonCodecProfile::CollectionResponse {
        max_string_bytes: 16,
    };
    let mut generated = profile.forecast_fragment(&program, &program.types[2], source);
    program.module_uses.append(&mut generated.module_uses);
    program.types.append(&mut generated.types);
    program.functions.append(&mut generated.functions);
    let canonical = crate::format::canonical(&program);
    let program = crate::parse(&canonical, "response.spx").unwrap();
    // Two string validity reads. Length, render operand and rendered
    // length for each of seven Assignment and eight Metrics fields.
    // Indexed vec_field calls and Report's nominal fields stay opaque.
    compare(&program, 2 + 3 * (7 + 8), false);
}
