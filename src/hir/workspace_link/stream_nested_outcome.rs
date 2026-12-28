//! Additive Project v32 private owning nested-outcome closure.
use super::*;

pub(crate) fn stream_nested_outcome_signature_admitted(
    program: &ResolvedProgram,
    f: &ResolvedFunction,
) -> bool {
    let index = &program.declarations;
    let copy =
        |ty| super::super::collection_outcome::nested::copy_record_helper_admitted(index, ty);
    let nested = |ty| {
        super::super::owned_collection_record::selector_admitted(ty, index)
            || super::super::collection_outcome::nested::admitted(index, ty)
            || super::super::collection_outcome::nested::record_payload_admitted(index, ty)
    };
    (super::stream_owned::return_admitted(index, &f.return_type)
        || nested(&f.return_type)
        || copy(&f.return_type))
        && f.params.iter().all(|parameter| {
            super::stream_owned::parameter_admitted(index, parameter)
                || (parameter.ownership == OwnershipMode::Value && copy(&parameter.ty))
                || (matches!(
                    parameter.ownership,
                    OwnershipMode::Own | OwnershipMode::Borrow
                ) && nested(&parameter.ty))
        })
        && (!crate::stdin_stream_ops::is_reader(&f.return_type)
            || crate::stdin_stream_ops::resolved_forward_signature(f))
}

pub(crate) fn validate_stream_nested_outcome_program(
    program: &ResolvedProgram,
    command: Option<&DeclarationId>,
) -> Result<(), Diagnostic> {
    super::stream_record::RecordStreamProfile::NestedOutcomes.validate(program, command)
}
