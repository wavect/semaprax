//! Lowering of seals, opens and releases for programs that `check` refuses.
//! A field with a text needs the record profile that opens with the gate.
use super::*;
use crate::cleanup_plan::sealed_outcome_fixture::{function, function_mut, moves, option, result};

fn lower(program: &ResolvedProgram, id: &str) -> Result<Vec<u8>, Diagnostic> {
    let layouts = VariantLayoutCache::build(program, VariantTarget::Wasm32).unwrap();
    let indexes = (0u32..)
        .zip(&program.functions)
        .map(|(index, function)| {
            let id = FunctionExecutionId::Monomorphic(function.id.clone());
            (id, 100 + index)
        })
        .collect::<HashMap<_, _>>();
    emit_function(
        program,
        function(program, id),
        &indexes,
        &HashMap::new(),
        &HashMap::new(),
        &layouts,
        None,
        None,
        None,
        None,
        None,
    )
}

#[test]
fn a_record_with_an_outcome_is_made_moved_opened_and_released() {
    for note in [
        option(ResolvedType::Bytes),
        result(ResolvedType::I64, ResolvedType::Bytes),
        result(ResolvedType::Bytes, ResolvedType::Bytes),
    ] {
        let program = moves(&note);
        for id in ["make", "replace", "retain", "open", "held", "round"] {
            let body = lower(&program, id);
            assert!(body.is_ok(), "{id} of {note:?}: {:?}", body.err());
        }
    }
}

#[test]
fn a_seal_and_an_open_of_another_variant_are_refused() {
    for id in ["make", "open"] {
        let mut program = moves(&option(ResolvedType::Bytes));
        let mut changed = 0;
        for block in &mut function_mut(&mut program, id).cleanup_plan.blocks {
            for transition in &mut block.transitions {
                let CleanupTransition::TransferVariant {
                    source,
                    destination,
                    variant,
                    ..
                } = transition
                else {
                    continue;
                };
                if !source.projections.is_empty() || !destination.projections.is_empty() {
                    *variant = DeclarationId::new(crate::prelude::RESULT_ID);
                    changed += 1;
                }
            }
        }
        assert_eq!(changed, 1, "{id}");
        assert!(lower(&program, id).is_err(), "{id}");
    }
}
