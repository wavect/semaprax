//! The row of words of a variant of Copy scalars in a vector (#3055): the
//! number of the case, then one word for each payload of each case
//! (`hir::copy_record_collection::variant_cases`). A word of a case that the
//! value is not holds zero. A value is read and written by its case, because
//! the payloads of the cases share their storage.
use super::super::super::{
    backend_error, c_case_symbol, c_field_symbol, CEmitter, COutput, CValue,
};
use crate::diagnostic::Diagnostic;
use crate::hir::{copy_record_collection, ResolvedType, ResolvedVariantCaseDeclaration};

impl<O: COutput> CEmitter<'_, O> {
    /// The tag of each case in the layout of `element`, in declaration order.
    fn variant_row_tags(
        &mut self,
        element: &ResolvedType,
        cases: &[ResolvedVariantCaseDeclaration],
    ) -> Result<Vec<String>, Diagnostic> {
        let layout = self.variant_layout(element)?;
        cases
            .iter()
            .map(|case| {
                layout
                    .case(&case.id)
                    .map(|found| found.tag.to_string())
                    .ok_or_else(|| backend_error("variant Vec element has no layout for a case"))
            })
            .collect()
    }

    /// Give `temporary` the value whose row is `words`.
    pub(super) fn emit_variant_from_row(
        &mut self,
        element: &ResolvedType,
        cases: &[ResolvedVariantCaseDeclaration],
        words: &[String],
        temporary: &str,
    ) -> Result<(), Diagnostic> {
        let tags = self.variant_row_tags(element, cases)?;
        self.line(&format!("memset(&{temporary}, 0, sizeof({temporary}));"));
        for (number, case) in cases.iter().enumerate() {
            let keyword = if number == 0 { "if" } else { "} else if" };
            self.line(&format!(
                "{keyword} ({} == UINT64_C({number})) {{",
                words[0]
            ));
            self.indent += 1;
            self.line(&format!(
                "{temporary}.spx_tag = UINT32_C({});",
                tags[number]
            ));
            for (index, field) in case.fields.iter().enumerate() {
                let word = &words[copy_record_collection::variant_word(cases, number, index)];
                // A node of the variant itself: its address.
                let scalar = if copy_record_collection::node_word(element, &field.ty) {
                    format!(
                        "(({})(uintptr_t)({word}))",
                        super::super::super::native_nodes::field_c_type(&field.ty)
                    )
                } else {
                    super::vec_bits_to_scalar(word, &field.ty)?
                };
                self.line(&format!(
                    "{temporary}.spx_payload.{}.{} = {scalar};",
                    c_case_symbol(&case.id),
                    c_field_symbol(&field.id)
                ));
            }
            self.indent -= 1;
        }
        self.line("} else {");
        self.indent += 1;
        self.line("spx_runtime_invariant_failure(\"variant Vec row names no case\");");
        self.indent -= 1;
        self.line("}");
        Ok(())
    }

    /// Fill `row`, an array of zero words, from the value `item`.
    pub(super) fn emit_row_from_variant(
        &mut self,
        element: &ResolvedType,
        cases: &[ResolvedVariantCaseDeclaration],
        item: &str,
        row: &str,
    ) -> Result<(), Diagnostic> {
        let tags = self.variant_row_tags(element, cases)?;
        for (number, case) in cases.iter().enumerate() {
            let keyword = if number == 0 { "if" } else { "} else if" };
            self.line(&format!(
                "{keyword} (({item}).spx_tag == UINT32_C({})) {{",
                tags[number]
            ));
            self.indent += 1;
            self.line(&format!("{row}[0] = UINT64_C({number});"));
            for (index, field) in case.fields.iter().enumerate() {
                let member = format!(
                    "({item}).spx_payload.{}.{}",
                    c_case_symbol(&case.id),
                    c_field_symbol(&field.id)
                );
                let bits = if copy_record_collection::node_word(element, &field.ty) {
                    format!("((uint64_t)(uintptr_t)({member}))")
                } else {
                    super::vec_scalar_to_bits(&CValue {
                        code: member,
                        ty: field.ty.clone(),
                    })
                };
                self.line(&format!(
                    "{row}[{}] = {bits};",
                    copy_record_collection::variant_word(cases, number, index)
                ));
            }
            self.indent -= 1;
        }
        self.line("} else {");
        self.indent += 1;
        self.line("spx_runtime_invariant_failure(\"variant Vec element names no case\");");
        self.indent -= 1;
        self.line("}");
        Ok(())
    }
}
