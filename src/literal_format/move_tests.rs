//! Owned formatter inputs must match the source move on every lowering.
use super::*;
use crate::cleanup_plan::{CleanupTransition, StorageId};
use crate::hir::{ResolvedExprKind, ResolvedFunction};

const SOURCE: &str = r#"module format.moves;
@id("render") fn render(first:string,second:string)->string {string_format("{}{}",first,second)}
@id("run") fn run()->i64 {string_len(render("a","b"))}
@id("app.main") fn main()->i64 {run()}
"#;

fn operands(function: &ResolvedFunction) -> Vec<&crate::hir::ResolvedExpr> {
    let mut args = Vec::new();
    crate::hir::function_value::walk(function, |expression| {
        if let ResolvedExprKind::LiteralFormat { args: fields, .. } = &expression.kind {
            args.extend(fields);
        }
    });
    args
}

#[test]
fn direct_formatter_places_transfer_into_group_and_forged_clone_plan_is_rejected() {
    let source = format!("{SOURCE}\n@id(\"copy\") fn copy(value:string)->string {{value}}");
    let ast = crate::check(&source, "format-moves.spx").unwrap();
    let program = crate::hir::resolve(&ast).unwrap();
    crate::hir::validate(&program).unwrap();
    crate::cleanup_plan::validate_program(&program).unwrap();
    let function = program
        .functions
        .iter()
        .find(|f| f.id.as_str() == "render")
        .unwrap();
    let args = operands(function);
    assert_eq!(args.len(), 2);
    assert_eq!(moving_string_operands(function).len(), 2);
    for (index, argument) in args.iter().enumerate() {
        let ResolvedExprKind::Place(place) = &argument.kind else {
            panic!("named owner")
        };
        let transfers = function.cleanup_plan.blocks.iter().flat_map(|b| &b.transitions)
            .filter(|transition| matches!(transition, CleanupTransition::Transfer { at, source, destination }
                if at == &argument.id && source.storage == StorageId::Value(place.root.clone())
                    && source.projections.is_empty()
                    && matches!(&destination.storage, StorageId::CallArgument {parameter_index, value_expression, ..}
                        if *parameter_index == index as u32 && value_expression == &argument.id)))
            .count();
        assert_eq!(transfers, 1);
        assert!(!function.cleanup_plan.blocks.iter().flat_map(|b| &b.transitions)
            .any(|transition| matches!(transition, CleanupTransition::Initialize {at, ..} if at == &argument.id)));
    }
    let copy = program
        .functions
        .iter()
        .find(|f| f.id.as_str() == "copy")
        .unwrap();
    assert!(moving_string_operands(copy).is_empty());
    assert!(copy
        .cleanup_plan
        .blocks
        .iter()
        .flat_map(|b| &b.transitions)
        .any(
            |transition| matches!(transition, CleanupTransition::Initialize {destination, ..}
            if matches!(destination.storage, StorageId::Temporary(_)))
        ));
    let first = args[0].id.clone();
    let mut forged = program.clone();
    let function = forged
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "render")
        .unwrap();
    let transfer = function
        .cleanup_plan
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.transitions)
        .find(
            |transition| matches!(transition, CleanupTransition::Transfer {at, ..} if at == &first),
        )
        .unwrap();
    let CleanupTransition::Transfer { source, .. } = transfer else {
        unreachable!()
    };
    source.storage = StorageId::Temporary(first);
    let wire = crate::cache_codec::encode(&forged).unwrap();
    assert!(crate::cleanup_plan::validate_program(&forged).is_err());
    assert!(crate::hir::validate(&forged).is_err());
    assert_eq!(crate::cache_codec::encode(&forged).unwrap(), wire);
}

#[test]
fn native_and_standalone_wasm_do_not_clone_formatter_place_arguments() {
    let ast = crate::check(SOURCE, "format-native-wasm-moves.spx").unwrap();
    let c = crate::codegen::emit_c(&ast).unwrap();
    assert!(!c.contains("= spx_string_clone("));
    let artifact = crate::wasm::internal_strings::emit_module(
        &ast,
        &["run".into()],
        crate::wasm::internal_strings::InternalStringOptions::default(),
    )
    .unwrap();
    let mut clones = 0;
    for payload in wasmparser::Parser::new(0).parse_all(artifact.wasm_bytes()) {
        if let wasmparser::Payload::CodeSectionEntry(body) = payload.unwrap() {
            let mut ops = body.get_operators_reader().unwrap();
            while !ops.eof() {
                // Standalone String import 1 is its frozen clone operation.
                if matches!(
                    ops.read().unwrap(),
                    wasmparser::Operator::Call { function_index: 1 }
                ) {
                    clones += 1;
                }
            }
        }
    }
    assert_eq!(clones, 0);
    assert!(artifact
        .runtime_source()
        .contains("(status===11||status===34)!==(cause!==null)"));
    assert!(artifact.runtime_source().contains("status===34)result=Object.freeze({kind:\"failure\",domain:\"semaprax.string-format.v1\",code:1})"));
}

#[test]
fn literal_format_transfer_inventory_charges_only_fresh_owners_before_insert() {
    use crate::bounded_output::{
        clear_active_floor, reserve_active_required, set_active_floor, with_limit_usage_refusal,
    };
    use crate::hir::funded::payer::Payer;
    use crate::hir::ExpressionId;
    use crate::test_allocation_observer::measure;
    use std::mem::{align_of, size_of};

    // Independent B=6 envelope, as for string_take. Cloning the ID shares
    // its text. Charge one internal node per new key, even within a leaf.
    let align = align_of::<ExpressionId>().max(align_of::<usize>());
    let node: usize = [
        size_of::<usize>(),
        2,
        2,
        11 * size_of::<ExpressionId>(),
        12 * size_of::<usize>(),
    ]
    .into_iter()
    .map(|n| n.div_ceil(align) * align)
    .sum();
    let render = |source: &str| {
        let ast = crate::check(source, "format-inventory.spx").unwrap();
        let program = crate::hir::resolve(&ast).unwrap();
        program
            .functions
            .iter()
            .find(|f| f.id.as_str() == "render")
            .unwrap()
            .clone()
    };
    let verify = |function: &ResolvedFunction, fresh: usize| {
        let mut payer = Payer::unlimited();
        let expected =
            checked_moving_string_operands_funded(function, &mut |b| payer.pay(b)).unwrap();
        assert_eq!(expected.len(), fresh);
        let required = fresh * node;
        let (_, baseline) = measure(|| {
            assert!(crate::string_ops::same_owner_concat_operands(function).is_empty());
            crate::hir::function_value::walk(function, |_| {});
        });
        let (((), observed), overflow, used, first) = with_limit_usage_refusal(required, || {
            measure(|| {
                let set = checked_moving_string_operands(function).unwrap();
                assert_eq!(set, expected);
                drop(set);
            })
        });
        assert_eq!((overflow, used, first), (false, required, None));
        assert!(!baseline.invalid && !observed.invalid);
        assert_eq!(observed.live, 0);
        assert_eq!(observed.allocated, observed.freed);
        let extra = observed.allocated - baseline.allocated;
        assert_eq!(extra > 0, fresh > 0);
        assert!(extra <= required);
        if fresh == 0 {
            return;
        }

        for (limit, floor) in [(0, 0), (required - 1, 0), (required, 1)] {
            let (((), dropped), overflow, used, first) = with_limit_usage_refusal(limit, || {
                assert!(set_active_floor(floor));
                let measured = measure(|| {
                    let err = checked_moving_string_operands(function).unwrap_err();
                    assert_eq!(err.code, "SPX-H006");
                    assert!(err.message.is_empty());
                });
                clear_active_floor();
                assert!(!reserve_active_required(0));
                measured
            });
            assert!(overflow);
            assert_eq!(used, if limit == 0 { 0 } else { required - node });
            let receipt = first.unwrap();
            assert_eq!(receipt.requested, node);
            assert_eq!(receipt.remaining, limit - used);
            assert_eq!(receipt.floor, floor);
            assert!(!dropped.invalid);
            assert_eq!(dropped.live, 0);
            assert_eq!(dropped.allocated, dropped.freed);
            if used == 0 {
                // In particular, do not insert and then undo the first key.
                assert_eq!(dropped.allocated, baseline.allocated);
            }
        }
    };

    for count in [1, 32] {
        let names: Vec<_> = (0..count).map(|i| format!("s{i}")).collect();
        let bindings: String = names.iter().map(|n| format!("let {n} = \"v\"; ")).collect();
        let fields = "{}".repeat(count);
        let values = names.join(", ");
        let source = format!(
            r#"module format.moves;
@id("render") fn render() -> string {{ {bindings}string_format("{fields}", {values}) }}
@id("app.main") fn main() -> i64 {{ string_len(render()) }}
"#
        );
        verify(&render(&source), count);
    }

    for (fields, fresh) in [(r#""a", 1"#, 0), ("first, string_take(second)", 2)] {
        let source = SOURCE.replace("first,second)", &format!("{fields})"));
        verify(&render(&source), fresh);
    }

    // Only the inventory sees this forged duplicate. It grants no admission.
    let mut function = render(SOURCE);
    let ResolvedExprKind::Block { tail, .. } = &mut function.body.kind else {
        panic!("render block");
    };
    let ResolvedExprKind::LiteralFormat { args, .. } = &mut tail.kind else {
        panic!("render call");
    };
    args[1].id = args[0].id.clone();
    verify(&function, 1);
}
