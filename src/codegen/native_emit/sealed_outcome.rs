//! The release of an owning `Option` or `Result` in a record field.
//!
//! The field is one owner of the cleanup plan. Its tag says at run time what it
//! holds, so each instance has one function that looks at the tag.
use super::*;
use crate::variant_layout::VariantFieldValueKind;

pub(in crate::codegen) fn outcome_drop(symbol: &str) -> String {
    format!("spx_outcome_drop_{symbol}")
}

pub(super) fn is_sealed(ty: &ResolvedType) -> bool {
    crate::cleanup::sealed_outcome_lifecycle(ty).is_some()
}

/// Whether a record of the program has an outcome that may hold `owner`.
pub(super) fn program_seals(program: &ResolvedProgram, owner: &ResolvedType) -> bool {
    program.types.iter().any(|item| {
        matches!(&item.kind, ResolvedTypeDeclarationKind::Record { fields }
        if fields.iter().any(|field| {
            matches!(&field.ty, ResolvedType::Nominal { arguments, .. }
                if is_sealed(&field.ty) && arguments.contains(owner))
        }))
    })
}

pub(super) fn emit_drops(
    output: &mut impl COutput,
    records: &AggregateLayoutCache,
    variants: &VariantLayoutCache,
) -> Result<(), Diagnostic> {
    let sealed = records
        .layouts()
        .flat_map(|record| &record.fields)
        .filter(|field| is_sealed(&field.ty))
        .map(|field| &field.ty)
        .collect::<BTreeSet<_>>();
    for ty in sealed {
        let layout = variants.layout(ty)?;
        let symbol = c_variant_symbol(ty);
        write!(
            output,
            "static __attribute__((unused)) void {}(struct {symbol} *value) {{\n    switch (value->spx_tag) {{\n",
            outcome_drop(&symbol)
        )
        .expect("writing to a string cannot fail");
        for case in &layout.cases {
            writeln!(output, "    case UINT32_C({}):", case.tag)
                .expect("writing to a string cannot fail");
            for field in &case.fields {
                let value = format!(
                    "value->spx_payload.{}.{}",
                    c_case_symbol(&case.case),
                    c_field_symbol(&field.field)
                );
                let written = match field.value_kind {
                    VariantFieldValueKind::Copy => continue,
                    VariantFieldValueKind::OwnedString => {
                        writeln!(output, "        spx_string_drop({value});")
                    }
                    VariantFieldValueKind::OwnedBytes => {
                        writeln!(output, "        spx_bytes_drop(&{value});")
                    }
                    _ => {
                        return Err(backend_error(
                            "a sealed outcome holds an owner without a release",
                        ));
                    }
                };
                written.expect("writing to a string cannot fail");
            }
            output.push_str("        break;\n");
        }
        output.push_str(
            "    default:\n        spx_runtime_invariant_failure(\"invalid sealed outcome tag\");\n    }\n    memset(value, 0, sizeof(*value));\n}\n",
        );
    }
    Ok(())
}
