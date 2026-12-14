//! Selective v15: old programs retain their exact prior prelude bytes.
pub(crate) fn contract_bytes() -> Vec<u8> {
    let mut bytes = super::advance_contract(
        crate::prelude::owned_leaf::contract_bytes(),
        super::SCHEMA_V14,
        super::SCHEMA_V15,
    )
    .into_bytes();
    bytes.extend_from_slice(b"operation core.vec.sort-by.v1:<descriptor> vec_sort_by <T>(own:Vec<T>,literal:keys)->own:Vec<T>\nrule explicit_record_sort keys:1..8 selector_bytes:1024 descriptor_bytes:16384 monomorphic_explicit_nominal complete_layout field_ids unique asc_desc stable reverse_operands same_owner_one_generation no_payload_copies no_replacement_array\nrule explicit_record_sort_metadata literal_is_not_runtime_String canonical_length_delimited_v1 independently_replayed_before_use\n");
    bytes
}
pub(crate) fn digest_text() -> String {
    super::contract_digest(&contract_bytes())
}
pub(crate) fn selection(
    program: &dyn crate::ast::program_source::ProgramSource,
) -> (bool, bool, bool) {
    let mut selected = (false, false, false);
    let mut uses = |function: &crate::ast::Function| {
        let mut pending = function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures)
            .collect::<Vec<_>>();
        while let Some(expr) = pending.pop() {
            if matches!(&expr.kind, crate::ast::ExprKind::Call {name,..} if name == crate::vec_ops::sort_keys::NAME)
            {
                selected.0 = true;
            }
            if matches!(&expr.kind, crate::ast::ExprKind::BorrowedUtf8Literal(_)) {
                selected.1 = true;
            }
            if matches!(&expr.kind, crate::ast::ExprKind::Call {name,..} if name == crate::vec_ops::string_slot::NAME)
            {
                selected.2 = true;
            }
            expr.for_each_child(|child| pending.push(child));
        }
    };
    for function in program.functions().profile_iter() {
        uses(function.payload());
    }
    for ty in program.types() {
        if let crate::ast::TypeDeclarationKind::Class { methods, .. } = &ty.kind {
            for function in methods {
                uses(function);
            }
        }
    }
    selected
}
