//! Closed borrowed-text helper sections shared by the internal aggregate route.
use super::*;
use crate::{str_ops::StrOp, string_ops::StringOp};

pub(super) fn helper_type(
    count: u32,
    types: &mut Vec<Signature>,
    indexes: &mut HashMap<Signature, u32>,
) -> Option<u32> {
    (count != 0).then(|| {
        intern_type(
            Signature {
                params: vec![I64, I64],
                results: vec![I32],
            },
            types,
            indexes,
        )
    })
}

pub(super) fn insert_indexes(
    count: u32,
    indexes: &mut HashMap<FunctionExecutionId, u32>,
) -> Result<(), Diagnostic> {
    if count == 0 {
        return Ok(());
    }
    let base = indexes
        .values()
        .copied()
        .min()
        .and_then(|index| index.checked_sub(count))
        .ok_or_else(|| error("borrowed text helper index extent is absent"))?;
    insert_at(indexes, base);
    Ok(())
}

fn predicate_key(op: StrOp) -> FunctionExecutionId {
    FunctionExecutionId::Monomorphic(DeclarationId::compiler(
        crate::hir::CompilerDeclaration::StrOperation(op),
    ))
}

pub(super) fn insert_at(indexes: &mut HashMap<FunctionExecutionId, u32>, base: u32) {
    indexes.insert(predicate_key(StrOp::StartsWith), base);
    indexes.insert(predicate_key(StrOp::Contains), base + 1);
}

pub(super) fn append_bodies(count: u32, code: &mut Vec<u8>) {
    if count == 0 {
        return;
    }
    let mut body = Vec::new();
    super::super::text_exports::emit_starts_with_body(&mut body);
    write_u32(code, body.len() as u32);
    code.extend(body);
    let mut body = Vec::new();
    super::super::text_exports::emit_contains_bounded_scan_body(&mut body);
    write_u32(code, body.len() as u32);
    code.extend(body);
}

// Internal aggregate String providers authenticate both tagged owned extents
// and ordinary guest ranges. A Str view preserves that same carrier; rotating
// it into a raw-memory helper would reinterpret a host token as a pointer.
impl Emitter<'_> {
    pub(super) fn emit_str_predicate(
        &mut self,
        op: StrOp,
        left: &Value,
        right: &Value,
        missing: &'static str,
    ) -> Result<(), Diagnostic> {
        let (operation, offset) = match op {
            StrOp::StartsWith => (StringOp::StartsWith, 1),
            StrOp::Contains => (StringOp::Contains, 2),
            _ => return Err(error(missing)),
        };
        let owned = FunctionExecutionId::Monomorphic(operation.resolved_id());
        let helper = if let Some(index) = self.function_indexes.get(&owned).copied() {
            self.get_scalar(left);
            self.get_scalar(right);
            index
        } else {
            self.emit_text_helper_view(left);
            self.emit_text_helper_view(right);
            if let Some(validator) = self.environment_utf8_index {
                // Environment predicates follow the host UTF-8 validator.
                validator + offset
            } else {
                self.function_indexes
                    .get(&predicate_key(op))
                    .copied()
                    .ok_or_else(|| error(missing))?
            }
        };
        self.output.push(0x10);
        write_u32(self.output, helper);
        Ok(())
    }

    pub(super) fn check_string_view_profile(&self) -> Result<(), Diagnostic> {
        if self.standalone_strings
            && !self
                .function_indexes
                .contains_key(&FunctionExecutionId::Monomorphic(
                    StringOp::Compare.resolved_id(),
                ))
        {
            return Err(error(
                "standalone internal-String profile does not admit borrowed str views",
            ));
        }
        Ok(())
    }

    pub(super) fn emit_string_view_carrier(&mut self, source: &Value) {
        self.get_scalar(source);
        if !self.standalone_strings {
            self.output.push(0x10);
            write_u32(self.output, BYTE_AS_SLICE_IMPORT);
        }
    }
}

#[cfg(test)]
#[path = "str_helpers/tests.rs"]
mod tests;
