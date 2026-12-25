//! The shape of an owning `Option` or `Result` in a record field.
//!
//! No source program reaches these walkers with such a field: `check` refuses
//! it. The tests therefore change one field of a checked record and derive the
//! inventory and the plan again.
use super::super::paid_type_facts::inventory_summary;
use super::*;
use crate::cleanup::{STRING_DROP_LIFECYCLE_ID, VARIANT_DROP_LIFECYCLE_ID};
use crate::hir::ResolvedProgram;

const SOURCE: &str = r#"module sealed.leaf;
@id("row") record Row {
    @id("row.name") name: string,
    @id("row.note") note: Option<i64>,
    @id("row.count") count: i64,
}
@id("outer") record Outer {
    @id("outer.tag") tag: i64,
    @id("outer.row") row: Row,
}
@id("take") fn take(row: own Row) -> i64 { 1 }
@id("relay") fn relay(row: own Row) -> i64 { take(row) }
@id("nest") fn nest(outer: own Outer) -> i64 { 1 }
@id("alone") fn alone(value: own Option<string>) -> i64 { 1 }
@id("main") fn main() -> i64 { 0 }
"#;

fn nominal(id: &str, arguments: Vec<ResolvedType>) -> ResolvedType {
    ResolvedType::Nominal {
        declaration: DeclarationId::new(id),
        arguments,
    }
}

fn with_note(note: ResolvedType) -> ResolvedProgram {
    let checked = crate::check(SOURCE, "sealed-leaf.spx").unwrap();
    let mut program = crate::hir::resolve(&checked).unwrap();
    let row = program
        .types
        .iter_mut()
        .find(|item| item.id.as_str() == "row")
        .unwrap();
    let ResolvedTypeDeclarationKind::Record { fields } = &mut row.kind else {
        panic!("`Row` is a record");
    };
    // The declaration index may share the payload, so the record gets its own.
    let mut changed = fields.to_vec();
    changed[1].ty = note;
    *fields = changed.into();
    let inventories = program
        .functions
        .iter()
        .map(|function| crate::cleanup::build_inventory(&program, function).unwrap())
        .collect::<Vec<_>>();
    for (function, inventory) in program.functions.iter_mut().zip(inventories) {
        function.cleanup = inventory;
    }
    crate::cleanup_plan::attach_program_plans(&mut program).unwrap();
    program
}

fn sealed() -> ResolvedProgram {
    with_note(nominal(
        crate::prelude::OPTION_ID,
        vec![ResolvedType::String],
    ))
}

fn function<'a>(program: &'a ResolvedProgram, id: &str) -> &'a ResolvedFunction {
    program
        .functions
        .iter()
        .find(|function| function.id.as_str() == id)
        .unwrap()
}

fn row(name: u32, note: Option<u32>) -> FieldLivenessShape {
    let leaf = |flag, lifecycle: &str| FieldLivenessShape::Leaf {
        flag: LivenessFlagId(flag),
        lifecycle: DeclarationId::new(lifecycle),
    };
    FieldLivenessShape::Record {
        declaration: DeclarationId::new("row"),
        fields: [
            ("row.name", leaf(name, STRING_DROP_LIFECYCLE_ID)),
            (
                "row.note",
                note.map_or(FieldLivenessShape::NoDrop, |flag| {
                    leaf(flag, VARIANT_DROP_LIFECYCLE_ID)
                }),
            ),
            ("row.count", FieldLivenessShape::NoDrop),
        ]
        .into_iter()
        .zip(0..)
        .map(|((field, shape), field_index)| FieldLiveness {
            field: DeclarationId::new(field),
            field_index,
            shape,
        })
        .collect(),
    }
}

fn replayed(
    program: &ResolvedProgram,
    function: &ResolvedFunction,
    ty: &ResolvedType,
) -> FieldLivenessShape {
    let mut flags = 0;
    let plain = expected_shape_for_type(program, function, ty, &mut flags).unwrap();
    let mut paid_flags = 0;
    let mut budget = ReplayBudget::new();
    let paid =
        expected_shape_for_type_paid(program, function, ty, &mut paid_flags, &mut budget).unwrap();
    assert_eq!(paid, plain);
    assert_eq!(paid_flags, flags);
    plain
}

#[test]
fn a_sealed_record_field_is_one_leaf_in_the_inventory_the_plan_and_the_replay() {
    let program = sealed();
    let take = function(&program, "take");
    assert_eq!(take.cleanup.slots[0].shape, row(0, Some(1)));
    assert_eq!(take.cleanup.flags.len(), 2);
    let note = &take.cleanup.flags[1];
    assert_eq!(note.lifecycle.as_str(), VARIANT_DROP_LIFECYCLE_ID);
    assert_eq!(note.place.projections, [DeclarationId::new("row.note")]);
    // The parameter is live as a whole; no case of it is tracked.
    assert_eq!(take.cleanup.entry_state.live_owned_parameters.len(), 1);
    assert!(take
        .cleanup
        .entry_state
        .conditional_owned_parameters
        .is_empty());
    assert_eq!(
        replayed(&program, take, &take.params[0].ty),
        row(0, Some(1))
    );

    // A call argument takes its shape from the plan builder, not the inventory.
    let relay = function(&program, "relay");
    let inventoried = relay.cleanup.slots.len();
    let argument = relay.cleanup_plan.slots[inventoried..]
        .iter()
        .find(|slot| slot.ty == relay.params[0].ty)
        .expect("the call argument has its own slot");
    let first = u32::try_from(relay.cleanup.flags.len()).unwrap();
    assert_eq!(argument.field_liveness_shape, row(first, Some(first + 1)));
}

#[test]
fn a_nested_sealed_field_selects_the_nested_schema_in_every_summary() {
    let program = sealed();
    for (id, nested, variant, flags) in [
        ("take", false, false, 2),
        ("nest", true, false, 2),
        ("alone", false, true, 1),
        ("main", false, false, 0),
    ] {
        let function = function(&program, id);
        let built = crate::cleanup::schema_summary::collect(&program, function).unwrap();
        let mut budget = ReplayBudget::new();
        let replayed = inventory_summary::collect(&program, function, &mut budget).unwrap();
        for (has_nested, has_variant, flag_count) in [
            (
                built.has_nested_owned_bytes,
                built.has_variant,
                built.flag_count,
            ),
            (
                replayed.has_nested_owned_bytes,
                replayed.has_variant,
                replayed.flag_count,
            ),
        ] {
            assert_eq!(
                (has_nested, has_variant, flag_count),
                (nested, variant, flags),
                "{id}"
            );
        }
    }
    let nest = function(&program, "nest");
    assert_eq!(nest.cleanup_plan.schema, CLEANUP_PLAN_SCHEMA_V7);
    let FieldLivenessShape::Record { fields, .. } = replayed(&program, nest, &nest.params[0].ty)
    else {
        panic!("`Outer` is a record");
    };
    assert_eq!(fields[0].shape, FieldLivenessShape::NoDrop);
    assert_eq!(fields[1].shape, row(0, Some(1)));
}

#[test]
fn a_standalone_outcome_keeps_its_cases_and_a_copy_outcome_owns_nothing() {
    let program = sealed();
    let alone = function(&program, "alone");
    let shape = replayed(&program, alone, &alone.params[0].ty);
    assert!(matches!(shape, FieldLivenessShape::Variant { .. }));
    assert_eq!(alone.cleanup.slots[0].shape, shape);
    assert_eq!(
        alone.cleanup.flags[0].lifecycle.as_str(),
        STRING_DROP_LIFECYCLE_ID
    );
    assert_eq!(
        alone.cleanup.entry_state.conditional_owned_parameters.len(),
        1
    );

    let copy = with_note(nominal(crate::prelude::OPTION_ID, vec![ResolvedType::I64]));
    let take = function(&copy, "take");
    assert_eq!(take.cleanup.slots[0].shape, row(0, None));
    assert_eq!(replayed(&copy, take, &take.params[0].ty), row(0, None));
}

#[test]
fn whole_moves_of_a_record_with_a_sealed_field_replay_and_drop_it_once() {
    let program = sealed();
    crate::cleanup_plan::validate_program(&program).unwrap();
    let dropped = |id: &str| {
        function(&program, id)
            .cleanup_plan
            .exits
            .iter()
            .flat_map(|exit| &exit.finalize_in_order)
            .filter(|action| action.lifecycle_id.as_str() == VARIANT_DROP_LIFECYCLE_ID)
            .map(|action| (action.active_case.is_some(), action.guard_flag))
            .collect::<Vec<_>>()
    };
    assert_eq!(dropped("take"), [(false, LivenessFlagId(1))]);
    assert_eq!(dropped("nest"), [(false, LivenessFlagId(1))]);
}

#[test]
fn a_forged_lifecycle_of_a_sealed_field_is_refused() {
    for forged in [STRING_DROP_LIFECYCLE_ID, "core.vec.drop", "row.drop"] {
        let mut program = sealed();
        let take = program
            .functions
            .iter_mut()
            .find(|function| function.id.as_str() == "take")
            .unwrap();
        // Every place that names the lifecycle agrees with the forgery.
        take.cleanup.flags[1].lifecycle = DeclarationId::new(forged);
        for shape in [
            &mut take.cleanup.slots[0].shape,
            &mut take.cleanup_plan.slots[0].field_liveness_shape,
        ] {
            let FieldLivenessShape::Record { fields, .. } = shape else {
                panic!("`Row` is a record");
            };
            let FieldLivenessShape::Leaf { lifecycle, .. } = &mut fields[1].shape else {
                panic!("the field is one leaf");
            };
            *lifecycle = DeclarationId::new(forged);
        }
        for action in take
            .cleanup_plan
            .exits
            .iter_mut()
            .flat_map(|exit| &mut exit.finalize_in_order)
        {
            if action.lifecycle_id.as_str() == VARIANT_DROP_LIFECYCLE_ID {
                action.lifecycle_id = DeclarationId::new(forged);
            }
        }
        assert!(
            super::super::validate_program(&program).is_err(),
            "{forged}"
        );
    }
}

#[test]
fn check_still_refuses_an_owning_outcome_in_a_record_field() {
    for (field, code) in [
        ("Option<string>", "SPX-T223"),
        ("Result<string, i64>", "SPX-T223"),
        ("Option<Bytes>", "SPX-T268"),
        ("Result<Bytes, i64>", "SPX-T268"),
    ] {
        let source = SOURCE.replace("note: Option<i64>", &format!("note: {field}"));
        let refused = crate::check(&source, "sealed-leaf.spx").unwrap_err();
        assert!(
            refused.iter().any(|diagnostic| diagnostic.code == code),
            "{field}: {refused:?}"
        );
    }
}
