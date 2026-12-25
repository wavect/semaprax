//! Additive Project v31 private nested collection-record closure.
use super::*;

pub(crate) fn stream_collection_record_signature_admitted(
    program: &ResolvedProgram,
    f: &ResolvedFunction,
) -> bool {
    let index = &program.declarations;
    let nested = |ty| super::super::owned_collection_record::selector_admitted(ty, index);
    (super::stream_owned::return_admitted(index, &f.return_type) || nested(&f.return_type))
        && f.params.iter().all(|parameter| {
            super::stream_owned::parameter_admitted(index, parameter)
                || (matches!(
                    parameter.ownership,
                    OwnershipMode::Own | OwnershipMode::Borrow
                ) && nested(&parameter.ty))
        })
        && (!crate::stdin_stream_ops::is_reader(&f.return_type)
            || crate::stdin_stream_ops::resolved_forward_signature(f))
}

pub(crate) fn validate_stream_collection_record_program(
    program: &ResolvedProgram,
    command: Option<&DeclarationId>,
) -> Result<(), Diagnostic> {
    super::stream_record::RecordStreamProfile::CollectionRecords.validate(program, command)
}
