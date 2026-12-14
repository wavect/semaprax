//! Hostile HIR must rederive catalogue signatures, ownership and lifecycle.
use super::*;
fn resolved() -> crate::hir::ResolvedProgram {
    let source = r#"module test.map_replay;
@id("map.read") fn read(map:borrow Map<i64,string>)->i64 {string_len(map_get_or<i64,string>(map,3,"missing"))}
@id("map.main") fn main()->i64 {let mut map=map_new<i64,string>(2usize);map=map_set<i64,string>(map,3,"abc");read(map)}"#;
    let source = crate::check(source, "map-replay.spx").unwrap();
    crate::hir::resolve(&source).unwrap()
}
#[test]
fn checked_collection_declarations_cannot_be_relabelled_or_relaid_out() {
    let baseline = resolved();
    for mutate in 0..3 {
        let mut program = baseline.clone();
        let decl = program
            .types
            .iter_mut()
            .find(|d| d.id.as_str() == MAP_ID)
            .unwrap();
        match mutate {
            0 => decl.name = "AuthoredMap".into(),
            1 => decl.type_parameters[0].index = 9,
            _ => decl.type_parameters.pop().map(|_| ()).unwrap(),
        };
        assert!(crate::hir::validate(&program).is_err());
        assert!(crate::wasm::emit_resolved_module(&program).is_err());
    }
}
#[test]
fn changed_collection_type_arguments_cannot_reuse_attached_ownership_proof() {
    let mut program = resolved();
    let main = program
        .functions
        .iter_mut()
        .find(|f| f.name == "main")
        .unwrap();
    let crate::hir::ResolvedExprKind::Block { statements, .. } = &mut main.body.kind else {
        panic!("block")
    };
    let crate::hir::ResolvedStatement::Assign { value, .. } = &mut statements[1] else {
        panic!("assignment")
    };
    let crate::hir::ResolvedExprKind::Call { type_arguments, .. } = &mut value.kind else {
        panic!("call")
    };
    type_arguments[1] = ResolvedType::Bytes;
    assert!(crate::hir::validate(&program).is_err());
}
#[test]
fn independent_generic_signatures_preserve_owner_and_copied_string_modes() {
    for op in MapOp::ALL {
        let types = if op.is_set() {
            vec![ResolvedType::String]
        } else if op == MapOp::Add {
            vec![ResolvedType::String, ResolvedType::I64]
        } else {
            vec![ResolvedType::I64, ResolvedType::String]
        };
        let (params, result) = op.resolved_signature(&types).unwrap();
        assert_eq!(params.len(), op.arity());
        let owner = crate::hir::FunctionExecutionId::Monomorphic(DeclarationId::new(op.id()));
        for (index, param) in params.iter().enumerate() {
            assert_eq!(param.id, ValueId::parameter(&owner, index));
        }
        assert!(op.resolved_signature(&[]).is_none());
        assert!(op
            .resolved_signature(&[ResolvedType::I64, ResolvedType::I64, ResolvedType::I64])
            .is_none());
        if !matches!(op, MapOp::New | MapOp::SetNew) {
            assert_eq!(
                params[0].ownership,
                if op.reopens() {
                    OwnershipMode::Own
                } else {
                    OwnershipMode::Borrow
                }
            );
        }
        if op.returns_collection() {
            assert!(is_collection(&result));
        }
    }
    assert!(MapOp::Set
        .resolved_signature(&[ResolvedType::F64, ResolvedType::String])
        .is_none());
    assert!(MapOp::Add
        .resolved_signature(&[ResolvedType::I64, ResolvedType::F64])
        .is_none());
}

#[test]
fn runtime_and_validation_signatures_preserve_catalogue_admission_and_modes() {
    use ResolvedType::*;
    fn compare(op: MapOp, types: &[ResolvedType]) {
        let full = op.resolved_signature(types);
        let runtime = op.operand_signature(types);
        let validation = op.type_signature(types);
        match (full, runtime, validation) {
            (None, None, None) => {}
            (
                Some((params, result)),
                Some((operands, runtime_result)),
                Some((inputs, validation_result)),
            ) => {
                assert_eq!(result, runtime_result);
                assert_eq!(result, validation_result);
                assert_eq!(params.len(), operands.len());
                assert_eq!(params.len(), inputs.len());
                for ((param, operand), ty) in params.iter().zip(operands).zip(inputs) {
                    assert_eq!(param.ty, ty);
                    assert_eq!(param.ty, operand.ty);
                    assert_eq!(param.ownership, operand.ownership);
                }
            }
            _ => panic!("inconsistent signature admission for {op:?} {types:?}"),
        }
    }

    let domain = [
        String, I64, I32, U8, Usize, Char, F32, F64, Bool, Bytes, SliceU8,
    ];
    for op in MapOp::ALL {
        compare(op, &[]);
        compare(op, &[I64, I64, I64]);
        for key in &domain {
            compare(op, std::slice::from_ref(key));
            for value in &domain {
                compare(op, &[key.clone(), value.clone()]);
            }
        }
    }
}

#[test]
fn canonical_cleanup_leaf_cannot_be_replayed_as_a_string_or_legacy_map() {
    let baseline = resolved();
    for forged in [
        crate::cleanup::STRING_DROP_LIFECYCLE_ID,
        crate::string_ops::MAP_DROP_LIFECYCLE_ID,
    ] {
        let mut program = baseline.clone();
        let main = program
            .functions
            .iter_mut()
            .find(|f| f.name == "main")
            .unwrap();
        let slot = main
            .cleanup_plan
            .slots
            .iter_mut()
            .find(|s| is_typed_collection(&s.ty))
            .unwrap();
        let crate::cleanup::FieldLivenessShape::Leaf { lifecycle, .. } =
            &mut slot.field_liveness_shape
        else {
            panic!("direct map leaf")
        };
        *lifecycle = DeclarationId::new(forged);
        assert!(crate::hir::validate(&program).is_err());
        assert!(crate::wasm::emit_resolved_module(&program).is_err());
    }
}

#[test]
fn authored_declarations_cannot_reuse_collection_operation_or_lifecycle_ids() {
    for id in reserved_ids() {
        let source = format!("module test.map_reserved; @id({id:?}) fn main()->i64 {{0}}");
        assert!(
            crate::check(&source, "map-reserved.spx").is_err(),
            "reserved identity {id}"
        );
    }
    for id in [MapOp::Set.id(), DROP_ID, "core.collection.wasm.checked.v2"] {
        let mut program = resolved();
        program
            .functions
            .iter_mut()
            .find(|f| f.name == "main")
            .unwrap()
            .id = DeclarationId::new(id);
        assert!(crate::hir::validate(&program).is_err());
        assert!(crate::wasm::emit_resolved_module(&program).is_err());
    }
}

#[test]
fn additive_transport_and_removal_select_the_collection_prelude() {
    for body in [
        "@id(\"map.borrow\") fn read(map:borrow Map<string,i64>)->usize {map_len(map)} @id(\"map.main\") fn main()->i64 {0}",
        "@id(\"map.carrier\") record Carrier {@id(\"map.field\") words:Map<string,i64>,} @id(\"map.main\") fn main()->i64 {0}",
        "@id(\"map.main\") fn main()->i64 {let mut map=map_new(1usize);map=map_remove(map,\"missing\");0}",
    ] {
        let source=format!("module test.map_selection; {body}");let program=crate::check(&source,"map-selection.spx").unwrap();assert!(program_uses(&program));
        assert_eq!(crate::prelude::selected_for_program(&program).0, crate::prelude::SCHEMA_V13);
    }
    let old = crate::check(
        "module test.old_map; @id(\"map.main\") fn main()->i64 {let map=map_new(1usize);0}",
        "old-map.spx",
    )
    .unwrap();
    assert!(!program_uses(&old));
    assert_eq!(
        crate::prelude::contract_bytes_v13(),
        include_bytes!("../../tests/fixtures/prelude-v13.contract")
    );
}

#[test]
fn legacy_collection_transport_emits_carriers_without_local_operations() {
    let source=crate::check("module test.map_header; @id(\"map.ignore\") fn ignore(map:borrow Map<string,i64>)->i64 {7} @id(\"map.main\") fn main()->i64 {0}","map-header.spx").unwrap();
    let program = crate::hir::resolve(&source).unwrap();
    let native = crate::codegen::emit_hir_c(&program).unwrap();
    assert!(native.contains("typedef struct spx_map_v1"));
    assert!(crate::wasm::emit_resolved_module(&program).is_ok());
}
