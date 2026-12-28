//! Sealing an owning outcome into a record field and opening it again.
use super::super::validate_program;
use super::*;
use crate::cleanup::{STRING_DROP_LIFECYCLE_ID, VARIANT_DROP_LIFECYCLE_ID};
use crate::cleanup_plan::sealed_outcome_fixture::{
    attach, constructed, declare_note, function, function_mut, moves, option, result,
};
use crate::hir::ResolvedProgram;

const NOTE: &str = "row.note";

fn is_note(place: &CleanupPlace) -> bool {
    matches!(place.projections.as_slice(), [field] if field.as_str() == NOTE)
}

/// How each transfer that touches the field moves it, in plan order.
fn note_moves(program: &ResolvedProgram, id: &str) -> Vec<&'static str> {
    function(program, id)
        .cleanup_plan
        .blocks
        .iter()
        .flat_map(|block| &block.transitions)
        .filter_map(|transition| match transition {
            CleanupTransition::TransferVariant {
                source,
                destination,
                ..
            } => match (is_note(source), is_note(destination)) {
                (false, true) => Some("seal"),
                (true, false) => Some("open"),
                (true, true) => Some("conditional field"),
                (false, false) => None,
            },
            CleanupTransition::Transfer {
                source,
                destination,
                ..
            } if is_note(source) || is_note(destination) => {
                Some(if is_note(source) && is_note(destination) {
                    "field"
                } else {
                    "unsealed"
                })
            }
            _ => None,
        })
        .collect()
}

fn outcomes() -> [ResolvedType; 5] {
    [
        option(ResolvedType::Bytes),
        option(ResolvedType::String),
        result(ResolvedType::Bytes, ResolvedType::I64),
        result(ResolvedType::I64, ResolvedType::String),
        result(ResolvedType::Bytes, ResolvedType::Bytes),
    ]
}

#[test]
fn construction_update_and_match_move_the_outcome_through_the_field() {
    for note in outcomes() {
        let program = moves(&note);
        crate::cleanup_plan::validate_program(&program).unwrap();
        for (id, expected) in [
            ("make", &["seal"][..]),
            ("replace", &["seal"][..]),
            ("retain", &["field"][..]),
            ("open", &["open"][..]),
            ("held", &["seal"][..]),
            ("round", &["seal", "open"][..]),
        ] {
            assert_eq!(note_moves(&program, id), expected, "{note:?} {id}");
        }
        // The record that a value replaces releases its own outcome.
        let released = function(&program, "replace")
            .cleanup_plan
            .exits
            .iter()
            .flat_map(|exit| &exit.finalize_in_order)
            .filter(|action| action.lifecycle_id.as_str() == VARIANT_DROP_LIFECYCLE_ID)
            .count();
        assert!(released > 0, "{note:?}");
    }
}

#[test]
fn a_case_that_is_constructed_in_place_is_sealed_with_or_without_a_payload() {
    let bytes = || ResolvedType::Bytes;
    for (expression, note) in [
        ("Option<Bytes>::Some { value: first }", option(bytes())),
        ("Option<Bytes>::None {}", option(bytes())),
        (
            "Result<Bytes, Bytes>::Ok { value: first }",
            result(bytes(), bytes()),
        ),
        (
            "Result<Bytes, Bytes>::Err { error: first }",
            result(bytes(), bytes()),
        ),
        (
            "Result<Bytes, i64>::Err { error: 1 }",
            result(bytes(), ResolvedType::I64),
        ),
    ] {
        let program = constructed(expression, &note);
        crate::cleanup_plan::validate_program(&program).unwrap();
        assert_eq!(note_moves(&program, "built"), ["seal"], "{expression}");
    }
}

/// Applies `forge` to the one transition of `id` that moves the field.
fn forged(id: &str, forge: impl Fn(&mut Vec<CleanupTransition>, usize)) -> Result<(), Diagnostic> {
    let mut program = moves(&option(ResolvedType::Bytes));
    validate_program(&program).unwrap();
    let block = function_mut(&mut program, id)
        .cleanup_plan
        .blocks
        .iter_mut()
        .find_map(|block| {
            let at = block.transitions.iter().position(|transition| {
                matches!(transition, CleanupTransition::TransferVariant { source, destination, .. }
                    if is_note(source) != is_note(destination))
            })?;
            Some((&mut block.transitions, at))
        });
    let (transitions, at) = block.expect("the function moves the field");
    forge(transitions, at);
    validate_program(&program)
}

#[test]
fn a_forged_seal_or_open_is_refused() {
    for id in ["make", "replace", "open"] {
        // Another variant than the one that both ends hold.
        assert!(forged(id, |transitions, at| {
            let CleanupTransition::TransferVariant { variant, .. } = &mut transitions[at] else {
                unreachable!()
            };
            *variant = DeclarationId::new(crate::prelude::RESULT_ID);
        })
        .is_err());
        // The same move twice, and none at all.
        assert!(forged(id, |transitions, at| {
            let again = transitions[at].clone();
            transitions.insert(at, again);
        })
        .is_err());
        assert!(forged(id, |transitions, at| {
            transitions.remove(at);
        })
        .is_err());
        // The move of one ordinary leaf, although the counts agree.
        assert!(forged(id, |transitions, at| {
            let CleanupTransition::TransferVariant {
                at: expression,
                source,
                destination,
                ..
            } = transitions[at].clone()
            else {
                unreachable!()
            };
            transitions[at] = CleanupTransition::Transfer {
                at: expression,
                source,
                destination,
            };
        })
        .is_err());
        // The ends in the other order.
        assert!(forged(id, |transitions, at| {
            let CleanupTransition::TransferVariant {
                source,
                destination,
                ..
            } = &mut transitions[at]
            else {
                unreachable!()
            };
            std::mem::swap(source, destination);
        })
        .is_err());
    }
}

#[test]
fn a_field_that_declares_another_outcome_is_refused() {
    for id in ["make", "open"] {
        let mut program = moves(&option(ResolvedType::Bytes));
        // The sealed leaf has the same shape and lifecycle for both types.
        declare_note(&mut program, &option(ResolvedType::String));
        let function = function(&program, id);
        let leaves = collect_leaves(function).unwrap();
        let (source, destination, variant) = note_transfer(function);
        assert!(!agree(
            &program,
            function,
            &leaves,
            source,
            destination,
            variant
        ));
        declare_note(&mut program, &option(ResolvedType::Bytes));
        let function = crate::cleanup_plan::sealed_outcome_fixture::function(&program, id);
        let (source, destination, variant) = note_transfer(function);
        assert!(agree(
            &program,
            function,
            &leaves,
            source,
            destination,
            variant
        ));
        // A payload is not the whole variable, and a record is not the field.
        let whole = |place: &CleanupPlace| CleanupPlace::whole(place.storage.clone());
        assert!(!agree(
            &program,
            function,
            &leaves,
            &whole(source),
            &whole(destination),
            variant
        ));
    }
}

fn note_transfer(function: &ResolvedFunction) -> (&CleanupPlace, &CleanupPlace, &DeclarationId) {
    function
        .cleanup_plan
        .blocks
        .iter()
        .flat_map(|block| &block.transitions)
        .find_map(|transition| match transition {
            CleanupTransition::TransferVariant {
                source,
                destination,
                variant,
                ..
            } if is_note(source) != is_note(destination) => Some((source, destination, variant)),
            _ => None,
        })
        .unwrap()
}

fn agree(
    program: &ResolvedProgram,
    function: &ResolvedFunction,
    leaves: &Leaves,
    source: &CleanupPlace,
    destination: &CleanupPlace,
    variant: &DeclarationId,
) -> bool {
    ends_agree(
        program,
        function,
        (source, &leaves.under(source)),
        (destination, &leaves.under(destination)),
        variant,
        leaves,
        &mut ReplayBudget::new(),
    )
    .unwrap()
}

#[test]
fn a_forged_lifecycle_of_the_field_is_refused() {
    let mut program = moves(&option(ResolvedType::Bytes));
    for slot in &mut function_mut(&mut program, "make").cleanup_plan.slots {
        if let FieldLivenessShape::Record { fields, .. } = &mut slot.field_liveness_shape {
            if let FieldLivenessShape::Leaf { lifecycle, .. } = &mut fields[1].shape {
                *lifecycle = DeclarationId::new(STRING_DROP_LIFECYCLE_ID);
            }
        }
    }
    assert!(validate_program(&program).is_err());
    attach(&mut program);
    validate_program(&program).unwrap();
}

fn state(live_order: Vec<LivenessFlagId>) -> PathState {
    PathState {
        renewals: BTreeMap::new(),
        live_order,
        conditional_variants: Vec::new(),
        pending_failure: None,
        selected_failure: None,
        staged_copy_result: None,
        published: false,
        returned: None,
    }
}

#[test]
fn an_open_needs_a_live_field_and_a_dead_variable() {
    let program = moves(&result(ResolvedType::Bytes, ResolvedType::Bytes));
    let function = function(&program, "open");
    let leaves = collect_leaves(function).unwrap();
    let (source, destination, variant) = note_transfer(function);
    let storage = function
        .cleanup_plan
        .slots
        .iter()
        .map(|slot| slot.storage.clone())
        .collect::<BTreeSet<_>>();
    let open = |state: &mut PathState| {
        replay(
            &program,
            function,
            state,
            (source, destination),
            variant,
            &storage,
            &leaves,
        )
    };
    let sealed = leaves.under(source);
    let payload = leaves.under(destination);
    assert_eq!((sealed.len(), payload.len()), (1, 2));

    let mut live = state(sealed.clone());
    assert!(open(&mut live).unwrap());
    assert!(live.live_order.is_empty());
    let [opened] = live.conditional_variants.as_slice() else {
        panic!("one variable is conditional");
    };
    assert_eq!(opened.root, *destination);
    assert_eq!(
        opened
            .cases
            .iter()
            .map(|(_, flags)| flags.as_slice())
            .collect::<Vec<_>>(),
        [&payload[..1], &payload[1..]]
    );

    // A second open, a dead field, and a variable that already owns a payload.
    assert!(open(&mut live).is_err());
    assert!(open(&mut state(Vec::new())).is_err());
    assert!(open(&mut state(vec![sealed[0], payload[1]])).is_err());
}

#[test]
fn a_seal_needs_a_live_variable_of_its_variant_and_a_dead_field() {
    let program = moves(&option(ResolvedType::Bytes));
    let function = function(&program, "make");
    let leaves = collect_leaves(function).unwrap();
    let (source, destination, variant) = note_transfer(function);
    let storage = function
        .cleanup_plan
        .slots
        .iter()
        .map(|slot| slot.storage.clone())
        .collect::<BTreeSet<_>>();
    let sealed = leaves.under(destination);
    let conditional = |variant: &str| {
        let mut state = state(Vec::new());
        state.conditional_variants.push(ReplayConditionalVariant {
            root: source.clone(),
            variant: DeclarationId::new(variant),
            cases: Vec::new(),
        });
        state
    };
    let seal = |state: &mut PathState| {
        replay(
            &program,
            function,
            state,
            (source, destination),
            variant,
            &storage,
            &leaves,
        )
    };
    let mut live = conditional(crate::prelude::OPTION_ID);
    assert!(seal(&mut live).unwrap());
    assert_eq!(live.live_order, sealed);
    assert!(live.conditional_variants.is_empty());

    assert!(seal(&mut live).is_err());
    assert!(seal(&mut state(Vec::new())).is_err());
    assert!(seal(&mut conditional(crate::prelude::RESULT_ID)).is_err());
    let mut occupied = conditional(crate::prelude::OPTION_ID);
    occupied.live_order = sealed;
    assert!(seal(&mut occupied).is_err());
}
