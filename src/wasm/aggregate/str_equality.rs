//! Compare actual authenticated borrowed text, never packed pointer identity.
use super::{
    error, require_type, value_type, write_u32, BinaryOp, Diagnostic, Emitter, ResolvedType, Value,
};

impl Emitter<'_> {
    pub(super) fn emit_borrowed_str_equality(
        &mut self,
        op: BinaryOp,
        left: &Value,
        right: &Value,
        destination: u32,
    ) -> Result<(), Diagnostic> {
        require_type(value_type(left), &ResolvedType::Str, "Str equality left")?;
        require_type(value_type(right), &ResolvedType::Str, "Str equality right")?;
        // The same predicate receiver as str_starts_with authenticates both
        // carriers even when their lengths differ. Tagged owners must never
        // be rotated into a guest-memory pointer.
        self.emit_str_predicate(
            crate::str_ops::StrOp::StartsWith,
            left,
            right,
            "Str equality predicate is not indexed",
        )?;
        self.get_scalar(left);
        self.output.push(0xa7);
        self.get_scalar(right);
        self.output.extend([0xa7, 0x46, 0x71]); // equal byte lengths AND prefix
        if op == BinaryOp::Ne {
            self.output.push(0x45);
        }
        self.output.push(0x21);
        write_u32(self.output, destination);
        Ok(())
    }
}
