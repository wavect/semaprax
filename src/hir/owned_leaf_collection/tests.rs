use super::*;
use crate::hir::{self, DeclarationId, IdentityOrigin, ResolvedProgram};
const SOURCE: &str = include_str!("../../../tests/fixtures/owned-leaf-collections.spx");
fn checked(source: &str) -> ResolvedProgram {
    let source = crate::check(source, "owned-leaf.spx").unwrap();
    let resolved = hir::resolve(&source).unwrap();
    hir::validate(&resolved).unwrap();
    resolved
}
fn entry() -> ResolvedType {
    ResolvedType::Nominal {
        declaration: DeclarationId::new("owned.leaf.entry"),
        arguments: Vec::new(),
    }
}

#[test]
fn owned_leaf_source_hir_graph_cache_and_interpreter_agree() {
    let ast = crate::check(SOURCE, "owned-leaf.spx").unwrap();
    let canonical = crate::format::canonical(&ast);
    let round = crate::check(&canonical, "owned-leaf.spx").unwrap();
    assert_eq!(crate::format::canonical(&round), canonical);
    let graph = crate::graph::to_json(&ast).unwrap();
    crate::graph::verify_json(&ast, &graph).unwrap();
    assert!(graph.contains("semaprax.prelude.v14"));
    assert!(crate::graph::verify_json(
        &ast,
        &graph.replace("semaprax.prelude.v14", "semaprax.prelude.v13")
    )
    .is_err());
    let resolved = checked(SOURCE);
    let wire = crate::cache_codec::encode(&resolved).unwrap();
    let restored: ResolvedProgram = crate::cache_codec::decode(&wire).unwrap();
    hir::validate(&restored).unwrap();
    assert_eq!(crate::cache_codec::encode(&restored).unwrap(), wire);
    hir::validate_stream_owned_program(&restored, None).unwrap();
    assert!(hir::validate_stream_record_program(&restored, None).is_err());
    let observed =
        crate::interpreter::evaluate_resolved_zero_arg_i64(&restored, "owned.leaf.main", 1_000_000)
            .unwrap();
    assert!(
        matches!(
            observed.outcome,
            crate::interpreter::ResolvedEvaluationOutcome::ReturnedI64(0)
        ),
        "{:?}",
        observed.outcome
    );
}

#[test]
fn automatic_field_identity_matches_its_record_and_name() {
    let source = SOURCE.replace(r#"@id("owned.leaf.payload") "#, "");
    let program = checked(&source);
    let id = DeclarationId::new("auto:field:owned.leaf.entry.payload");
    let declared = program.declarations.declaration(&id).unwrap();
    assert_eq!(declared.identity_origin, IdentityOrigin::Automatic);
    assert!(layout(&program.declarations, &entry()).is_some());
}

#[test]
fn owned_leaf_metadata_and_source_drift_cannot_forge_admission() {
    let program = checked(SOURCE);
    let shape = layout(&program.declarations, &entry()).unwrap();
    assert_eq!(
        shape.owned_fields[0],
        Some(OwnedField {
            index: 0,
            kind: OwnedLeafKind::String
        })
    );
    assert_eq!(
        shape.owned_fields[1],
        Some(OwnedField {
            index: 2,
            kind: OwnedLeafKind::Bytes
        })
    );
    assert_eq!(shape.capacity(), 4096);
    // A field may keep the automatic identity that the parser gives it, but a
    // written identity is not automatic, and no field here is the compiler's.
    for origin in [IdentityOrigin::Automatic, IdentityOrigin::CompilerOwned] {
        for (declaration, name) in [("owned.leaf.key", "field"), ("owned.leaf.entry", "record")] {
            let mut forged = program.clone();
            forged
                .declarations
                .declarations
                .get_mut(&DeclarationId::new(declaration))
                .unwrap()
                .identity_origin = origin;
            assert!(
                layout(&forged.declarations, &entry()).is_none(),
                "{name}: {origin:?}"
            );
            assert!(hir::validate(&forged).is_err(), "{name}: {origin:?}");
        }
    }
    let unnamed = checked(&SOURCE.replace("@id(\"owned.leaf.key\") ", ""));
    assert!(layout(&unnamed.declarations, &entry()).is_some());
    let mut forged = program.clone();
    forged
        .declarations
        .record_fields
        .get_mut(&DeclarationId::new("owned.leaf.entry"))
        .unwrap()[0]
        .ty = ResolvedType::Bytes;
    assert!(hir::validate(&forged).is_err());
    let ast = crate::check(SOURCE, "owned-leaf.spx").unwrap();
    let graph = crate::graph::to_json(&ast).unwrap();
    let drift = crate::check(
        &SOURCE
            .replace("count: i64", "count: i32")
            .replace("count: 20", "count: 20i32")
            .replace("count: 10", "count: 10i32")
            .replace("count: 30", "count: 30i32"),
        "owned-leaf.spx",
    );
    // Even a type-changing edit that independently refuses cannot re-use the
    // old source-bound graph. The admitted value edit exercises the exact gate.
    assert!(drift.is_err());
    let changed =
        crate::check(&SOURCE.replace("count: 20", "count: 21"), "owned-leaf.spx").unwrap();
    assert!(crate::graph::verify_json(&changed, &graph).is_err());
}

#[test]
fn old_owned_vector_operations_and_primitive_bytes_stay_closed() {
    for (ty, operation) in [
        ("string", "vec_get<string>(v,0usize)"),
        ("string", "vec_set<string>(v,0usize,\"a\")"),
        ("Bytes", "vec_sort<Bytes>(v)"),
        ("Bytes", "vec_clone_at<Bytes>(v,0usize)"),
        ("i64", "vec_clone_at<i64>(v,0usize)"),
    ] {
        let source = format!(
            "module t; @id(\"t.main\") fn main()->i64{{let v=vec_with_capacity<{ty}>(0usize);let bad={operation};0}}"
        );
        let errors = crate::check(&source, "old-operations.spx").unwrap_err();
        assert!(errors.iter().any(|d| d.code == "SPX-T281"), "{errors:?}");
    }
    // `vec_sort<string>` is a spelling of the owned sort. The scalar sort itself
    // still takes no text.
    let sorted = |operation: &str| {
        let source = format!(
            "module t; @id(\"t.main\") fn main()->i64{{let v=vec_with_capacity<string>(0usize);let w={operation}<string>(v);0}}"
        );
        crate::format::canonical(&crate::check(&source, "sort.spx").unwrap())
    };
    assert_eq!(sorted("vec_sort"), sorted("vec_sort_owned"));
    let declarations = &checked(SOURCE).declarations;
    for (operation, admitted) in [
        (crate::vec_ops::VecOp::Sort, false),
        (crate::vec_ops::VecOp::SortOwned, true),
    ] {
        assert_eq!(
            vec_operation_admitted(declarations, operation, &ResolvedType::String),
            admitted
        );
    }
}

#[test]
fn owned_leaf_replacement_rejects_reusing_the_consumed_element() {
    let source = "module t; @id(\"t.main\") fn main()->i64 {let v=vec_with_capacity<string>(1usize);let text=string_from_i64(7);let w=vec_push<string>(v,text);string_len(text)}";
    let errors = crate::check(source, "moved-owned-leaf.spx").unwrap_err();
    assert!(errors.iter().any(|d| d.code == "SPX-O101"), "{errors:?}");
}

#[test]
fn unused_new_operation_is_rejected_by_old_profile_before_reachability() {
    let source = "module t; @id(\"t.unused\") fn unused()->i64 {let v=vec_with_capacity<string>(0usize);0} @id(\"t.main\") fn main()->i64 {0}";
    let program = checked(source);
    let unused = program
        .functions
        .iter()
        .find(|f| f.id.as_str() == "t.unused")
        .unwrap();
    assert!(function_requires_profile_by(unused, |id| program
        .types
        .iter()
        .find(|ty| &ty.id == id)));
    assert!(hir::validate_stream_record_program(&program, None).is_err());
    hir::validate_stream_owned_program(&program, None).unwrap();
}

#[test]
fn scalar_root_cannot_replay_new_owned_vectors_under_old_stream_profiles() {
    for body in [
        "let rows=vec_with_capacity<string>(0usize);0",
        "let rows=vec_with_capacity<string>(0usize);let sorted=vec_sort_owned<string>(rows);0",
    ] {
        let source = format!("module t; @id(\"entry\") fn main()->i64 {{{body}}}");
        let program = checked(&source);
        let main = &program.functions[0];
        assert!(hir::authored_nominal_declarations(main).is_empty());
        assert!(program_requires_profile(&program));
        assert!(hir::validate_stream_text_program(&program, None).is_err());
        assert!(hir::validate_stream_data_program(&program, None).is_err());
        assert!(hir::validate_stream_record_program(&program, None).is_err());
        hir::validate_stream_owned_program(&program, None).unwrap();
    }
    let legacy = checked(
        "module t; @id(\"entry\") fn main()->i64 {let rows=vec_with_capacity<i64>(0usize);0}",
    );
    assert!(!program_requires_profile(&legacy));
    hir::validate_stream_text_program(&legacy, None).unwrap();
    hir::validate_stream_data_program(&legacy, None).unwrap();
    hir::validate_stream_record_program(&legacy, None).unwrap();
}

#[test]
fn owned_byte_clone_retains_the_existing_no_allocation_in_loops_boundary() {
    let source = r#"module leaf.byte_loop;
@id("row") record Row { @id("row.payload") payload:Bytes, }
@id("entry") fn main()->i64 {
 let row=Row{payload:bytes_zeroed(0usize)};
 let rows=vec_push<Row>(vec_with_capacity<Row>(1usize),row);
 let mut i=0usize;
 while i<1usize { let clone=vec_clone_at<Row>(rows,0usize); i=i+1usize; 0 }
 0
}
"#;
    let diagnostics = crate::check(source, "clone-loop.spx").unwrap_err();
    assert!(
        diagnostics.iter().any(|d| d.code == "SPX-T267"
            && d.message.contains("vec_clone_at")
            && d.message.contains("while")),
        "{diagnostics:?}"
    );
}

#[test]
fn owned_leaf_string_vectors_can_clone_and_replace_in_bounded_loops() {
    let source = "module t; @id(\"t.main\") fn main()->i64 {let mut v=vec_with_capacity<string>(2usize);v=vec_push<string>(v,\"a\");v=vec_push<string>(v,\"b\");let mut index=0usize;while index<vec_len<string>(v){let item=vec_clone_at<string>(v,index);v=vec_replace<string>(v,index,string_concat(item,\"x\"));index=index+1usize;0}let a=vec_clone_at<string>(v,0usize);let b=vec_clone_at<string>(v,1usize);if a==\"ax\"&&b==\"bx\"{0}else{1}}";
    let program = checked(source);
    let outcome =
        crate::interpreter::evaluate_resolved_zero_arg_i64(&program, "t.main", 1_000_000).unwrap();
    assert!(matches!(
        outcome.outcome,
        crate::interpreter::ResolvedEvaluationOutcome::ReturnedI64(0)
    ));
}

#[test]
fn every_owned_position_and_mixed_kind_uses_independent_descriptor_charges() {
    for fields in [
        vec!["string"],
        vec!["Bytes"],
        vec!["string", "i64", "Bytes"],
        vec![
            "bool", "string", "i32", "string", "u8", "usize", "f32", "f64",
        ],
        vec!["string", "string", "string"],
        vec![
            "string", "Bytes", "string", "Bytes", "string", "Bytes", "string", "Bytes",
        ],
    ] {
        let declarations = fields
            .iter()
            .enumerate()
            .map(|(index, ty)| format!("@id(\"r.{index}\") f{index}:{ty},"))
            .collect::<String>();
        let source = format!(
            "module t;@id(\"r\") record R{{{declarations}}}@id(\"unused\") fn unused(v:own Vec<R>)->i64{{0}}@id(\"main\") fn main()->i64{{0}}"
        );
        let program = checked(&source);
        let ty = ResolvedType::Nominal {
            declaration: DeclarationId::new("r"),
            arguments: Vec::new(),
        };
        let descriptor = layout(&program.declarations, &ty).unwrap();
        let owned = fields
            .iter()
            .filter(|ty| matches!(**ty, "string" | "Bytes"))
            .count();
        assert_eq!(descriptor.owned_count, owned);
        assert_eq!(descriptor.scalar_count, fields.len() - owned);
        for field in descriptor.owned_fields.iter().flatten() {
            assert_eq!(
                field.kind,
                if fields[field.index] == "string" {
                    OwnedLeafKind::String
                } else {
                    OwnedLeafKind::Bytes
                }
            );
        }
        let contract = descriptor.contract_capacity();
        assert!(contract * owned as u64 * 16 <= crate::vec_ops::MAX_OWNED_PAYLOAD_BYTES);
        assert!(contract * descriptor.scalar_count as u64 <= crate::vec_ops::MAX_CAPACITY);
        let limit = if fields.contains(&"Bytes") {
            contract
        } else {
            crate::vec_ops::element_limit(descriptor.scalar_count as u64, owned as u64)
        };
        assert_eq!(descriptor.capacity(), limit);
        assert!(limit >= contract);
    }
}

#[test]
fn new_operations_keep_other_vectors_and_automatic_records_refused() {
    for (identity, fields) in [
        (
            "@id(\"r\")",
            "@id(\"r.a\") a:string,@id(\"r.b\") b:string,@id(\"r.c\") c:Vec<Vec<i64>>,",
        ),
        (
            "@id(\"r\")",
            "@id(\"r.a\") a:string,@id(\"r.b\") b:string,c:Vec<i64>,",
        ),
        ("", "@id(\"r.a\") a:string,"),
    ] {
        let source = format!(
            "module t;{identity} record R{{{fields}}}@id(\"main\") fn main()->i64{{let v=vec_with_capacity<R>(0usize);let w=vec_reserve_owned<R>(v,1usize);0}}"
        );
        let errors = crate::check(&source, "closed-shape.spx").unwrap_err();
        assert!(errors.iter().any(|d| d.code == "SPX-T281"), "{errors:?}");
    }
}

/// A vector of scalars is one owned leaf of its record. It keeps the bound of
/// the contract, and the operations that order or select rows stay refused.
#[test]
fn a_vector_of_scalars_is_an_owned_field_without_an_order() {
    let source = |body: &str| {
        format!(
            "module t;@id(\"r\") record R{{@id(\"r.a\") a:string,@id(\"r.b\") b:i64,@id(\"r.c\") c:Vec<i64>,}}@id(\"main\") fn main()->i64{{let v=vec_with_capacity<R>(0usize);{body}}}"
        )
    };
    let program = checked(&source("let w=vec_reserve_owned<R>(v,1usize);0"));
    let element = ResolvedType::Nominal {
        declaration: DeclarationId::new("r"),
        arguments: Vec::new(),
    };
    let found = layout(&program.declarations, &element).unwrap();
    assert_eq!((found.scalar_count, found.owned_count), (1, 2));
    assert_eq!(
        found.owned_fields[1],
        Some(OwnedField {
            index: 2,
            kind: OwnedLeafKind::ScalarVec
        })
    );
    assert!(found.holds_rows());
    assert_eq!(found.capacity(), 4096);
    assert!(runtime_element(&program.declarations, &element));
    assert!(!iterator_element(&program.declarations, &element));
    for body in [
        "let w=vec_sort_owned<R>(v);0",
        "let w=vec_sort_by<R>(v,\"b:asc\");0",
        "let w=vec_update_field<R>(v,0usize,\"b\",1);0",
    ] {
        assert!(
            crate::check(&source(body), "no-order.spx").is_err(),
            "{body}"
        );
    }
}

#[test]
fn owned_leaf_loop_helpers_and_field_views_replay_ordinary_loans() {
    let source = r#"module row.loop;
@id("r") record R { @id("r.text") text:string,@id("r.count") count:i64, }
@id("observe") fn observe(value:borrow R)->i64 { value.count }
@id("entry") fn main()->i64 {
 let mut rows=vec_with_capacity<R>(2usize);
 let mut i=0usize;
 while i<2usize { rows=vec_push<R>(rows,R{text:"key",count:4});i=i+1usize;0 }
 let mut total=0;
 i=0usize;
 while i<vec_len<R>(rows) {
   let row=vec_clone_at<R>(rows,i);
   let n={let text=string_as_str(row.text);str_len_bytes(text)};
   total=total+observe(row)+n;
   i=i+1usize;
   0
 }
 if total==14 {0}else{1}
}"#;
    let program = checked(source);
    let observed =
        crate::interpreter::evaluate_resolved_zero_arg_i64(&program, "entry", 1_000_000).unwrap();
    assert!(
        matches!(
            observed.outcome,
            crate::interpreter::ResolvedEvaluationOutcome::ReturnedI64(0)
        ),
        "{:?}",
        observed.outcome
    );
}

/// A vector of flat Copy records owns nothing but its block, as one of scalars
/// does, and one of texts or of flat records of them ends one level down. What
/// owns more inside has no storage in a row.
#[test]
fn a_vector_of_flat_records_or_texts_is_an_owned_field() {
    let source = |row: &str| {
        format!(
            "module t;@id(\"m\") record M{{@id(\"m.a\") a:i64,@id(\"m.b\") b:bool,}}@id(\"n\") record N{{@id(\"n.a\") a:string,@id(\"n.b\") b:i64,}}@id(\"o\") record O{{@id(\"o.a\") a:string,@id(\"o.b\") b:Bytes,}}@id(\"p\") record P{{@id(\"p.a\") a:string,@id(\"p.b\") b:Vec<i64>,}}@id(\"r\") record R{{@id(\"r.a\") a:string,@id(\"r.c\") c:Vec<{row}>,}}@id(\"main\") fn main()->i64{{let v=vec_with_capacity<R>(0usize);0}}"
        )
    };
    for (row, owners) in [("M", false), ("string", true), ("N", true)] {
        let program = checked(&source(row));
        let element = ResolvedType::Nominal {
            declaration: DeclarationId::new("r"),
            arguments: Vec::new(),
        };
        let found = layout(&program.declarations, &element).unwrap();
        assert_eq!((found.scalar_count, found.owned_count), (0, 2));
        assert_eq!(
            found.owned_fields[1],
            Some(OwnedField {
                index: 1,
                kind: OwnedLeafKind::ScalarVec
            })
        );
        assert!(found.holds_rows());
        assert_eq!(found.capacity(), 4096);
        let list = &found.fields.unwrap()[1].ty;
        assert_eq!(owner_rows(&program.declarations, list).is_some(), owners);
        assert_eq!(record_rows(&program.declarations, list).is_none(), owners);
        assert_eq!(
            crate::vec_ops::nested::resolved_uses_owners(&program),
            owners
        );
    }
    for row in ["Vec<i64>", "O", "P"] {
        let errors = crate::check(&source(row), "owning-rows.spx").unwrap_err();
        assert!(errors.iter().any(|d| d.code == "SPX-T281"), "{errors:?}");
    }
}
