//! The C of a seal and of an open, for programs that `check` does not admit yet.
use super::*;
use crate::aggregate_layout::{AggregateFieldValueKind, AggregateLayout, AggregateTarget};
use crate::cleanup_plan::sealed_outcome_fixture::{function, moves, nominal, option, result};
use crate::hir::{
    ResolvedExpr, ResolvedExprKind, ResolvedMatchPattern, ResolvedProgram,
    ResolvedRecordMatchFieldPattern,
};

fn outcomes() -> [ResolvedType; 5] {
    [
        option(ResolvedType::String),
        option(ResolvedType::Bytes),
        result(ResolvedType::String, ResolvedType::I64),
        result(ResolvedType::I64, ResolvedType::Bytes),
        result(ResolvedType::Bytes, ResolvedType::Bytes),
    ]
}

fn plan(program: &ResolvedProgram, layouts: &VariantLayoutCache, id: &str) -> NativeBytesPlan {
    NativeBytesPlan::build_in(
        function(program, id),
        Some((&program.declarations, layouts)),
    )
    .unwrap()
    .unwrap()
}

fn tail<'a>(program: &'a ResolvedProgram, id: &str) -> &'a ResolvedExpr {
    let ResolvedExprKind::Block { tail, .. } = &function(program, id).body.kind else {
        panic!("the body is a block");
    };
    tail
}

#[test]
fn a_record_field_has_the_layout_of_its_outcome() {
    for note in outcomes() {
        let program = moves(&note);
        for target in [AggregateTarget::Native64, AggregateTarget::Wasm32] {
            let row = nominal("row", Vec::new());
            let record = AggregateLayout::for_type(&program, target, &row).unwrap();
            let outcome = VariantLayout::for_type(&program, target, &note).unwrap();
            let field = record.field(&DeclarationId::new("row.note")).unwrap();
            assert_eq!(field.value_kind, AggregateFieldValueKind::OwnedOutcome);
            assert_eq!((field.size, field.align), (outcome.size, outcome.align));
        }
    }
}

#[test]
fn a_seal_copies_the_struct_and_an_open_reads_its_tag() {
    for note in outcomes() {
        let program = moves(&note);
        let layouts = VariantLayoutCache::build(&program, AggregateTarget::Native64).unwrap();
        let layout = layouts.layout(&note).unwrap();

        let make = plan(&program, &layouts, "make");
        let ResolvedExprKind::ConstructRecord { fields, .. } = &tail(&program, "make").kind else {
            panic!("the body ends in a record");
        };
        let sealed = make
            .apply_variant_at(&fields[1].value.id, "carrier", layout)
            .unwrap();
        let owners = layout
            .cases
            .iter()
            .flat_map(|case| &case.fields)
            .filter(|field| matches!(field.ty, ResolvedType::Bytes | ResolvedType::String))
            .count();
        assert!(sealed.contains(" = carrier;\n"), "{sealed}");
        assert_eq!(
            sealed.matches("dead active owned variant field").count(),
            owners
        );
        assert!(sealed.trim_end().ends_with(" = true;"), "{sealed}");

        let open = plan(&program, &layouts, "open");
        let expression = tail(&program, "open");
        let ResolvedExprKind::Match { arms, .. } = &expression.kind else {
            panic!("the body ends in a match");
        };
        let ResolvedMatchPattern::Record { fields, .. } = &arms[0].pattern else {
            panic!("the arm destructures a record");
        };
        let ResolvedRecordMatchFieldPattern::Binding(note) = &fields[1].pattern else {
            panic!("the arm binds the field");
        };
        let binding = StorageId::Value(note.id.clone());
        let anchors = BTreeSet::from([binding.clone()]);
        let entry = open
            .record_match_phase(&expression.id, &anchors, true, false)
            .unwrap();
        let field = open.opened_outcome(&binding).unwrap();
        assert!(
            entry.contains(&format!("(({field}).spx_tag == ")),
            "{entry}"
        );
        assert_eq!(entry.matches("result leaf already live").count(), owners);
        assert_eq!(entry.matches("opened outcome field is dead").count(), 1);

        // Without the declarations no leaf is dropped in silence.
        assert!(NativeBytesPlan::build(function(&program, "make")).is_err());
    }
}
