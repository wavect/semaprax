//! Native reads of named `str` views by read-only String operations.
//!
//! An operation over String owners keeps its ordinary helper. When an operand
//! is a view, every text operand is passed as its address and byte length, so
//! no String is built from the view.

use super::{backend_error, CEmitter, COutput, CValue};
use crate::diagnostic::Diagnostic;
use crate::hir::{ResolvedExpr, ResolvedProgram, ResolvedType};
use crate::string_ops::StringOp;

/// Whether a reachable function reads a view through one of the helpers below.
/// The Text Toolkit carries its own span helpers.
pub(super) fn program_reads_views(program: &ResolvedProgram, include_instances: bool) -> bool {
    let mut pending = super::string_runtime_functions(program, include_instances)
        .into_iter()
        .map(|function| &function.body)
        .collect::<Vec<_>>();
    while let Some(expression) = pending.pop() {
        if let crate::hir::ResolvedExprKind::Call { callee, .. } = &expression.kind {
            if crate::string_ops::by_id(callee.as_str()).is_some_and(has_span_helper)
                && crate::string_ops::conditions::call_reads(expression)
                    .iter()
                    .any(|argument| crate::string_ops::conditions::view_source(argument).is_some())
            {
                return true;
            }
        }
        pending.extend(super::function_value::resolved_expr_children(expression));
    }
    false
}

fn has_span_helper(op: StringOp) -> bool {
    matches!(
        op,
        StringOp::StartsWith | StringOp::Contains | StringOp::LenChars | StringOp::Compare
    )
}

impl<O: COutput> CEmitter<'_, O> {
    /// The view behind an operand that this operation reads in place.
    pub(super) fn emit_view_operand(
        &mut self,
        argument: &ResolvedExpr,
    ) -> Result<Option<CValue>, Diagnostic> {
        if !self.string_condition_reads.contains(&argument.id) {
            return Ok(None);
        }
        let Some(view) = crate::string_ops::conditions::view_source(argument) else {
            return Ok(None);
        };
        let value = self.emit_expr(view)?;
        self.require_type(&value.ty, &ResolvedType::Str, "String view operand")?;
        Ok(Some(value))
    }

    /// Address and byte length of one text operand, for a span helper.
    pub(super) fn text_span(&self, value: &CValue) -> String {
        let code = &value.code;
        if value.ty == ResolvedType::Str {
            format!("(const char *)({code}).data, ({code}).len")
        } else if self.output_profile.string_runtime().length_delimited {
            format!("{code}, spx_string_length_v10({code})")
        } else {
            format!("{code}, (uint64_t)strlen({code})")
        }
    }

    /// Returns whether the operation was emitted over spans.
    pub(super) fn emit_view_read(
        &mut self,
        op: StringOp,
        arguments: &[CValue],
        temporary: &str,
    ) -> Result<bool, Diagnostic> {
        if !crate::string_ops::conditions::is_read_only(op)
            || op.is_text_toolkit()
            || !arguments.iter().any(|value| value.ty == ResolvedType::Str)
        {
            return Ok(false);
        }
        let first = self.text_span(&arguments[0]);
        let value = match op {
            StringOp::Len => format!("(int64_t)({}).len", arguments[0].code),
            StringOp::IsEmpty => format!("({}).len == UINT64_C(0)", arguments[0].code),
            StringOp::LenChars => format!("spx_text_len_chars_v1({first})"),
            StringOp::StartsWith | StringOp::Contains | StringOp::Compare => {
                let helper = match op {
                    StringOp::StartsWith => "starts_with",
                    StringOp::Contains => "contains",
                    _ => "compare",
                };
                let second = self.text_span(&arguments[1]);
                format!("spx_text_{helper}_v1({first}, {second})")
            }
            StringOp::FromStr => return Ok(false),
            _ => return Err(backend_error("operation does not read a String view")),
        };
        self.line(&format!("{temporary} = {value};"));
        Ok(true)
    }
}

pub(super) const RUNTIME_C: &str = r#"static __attribute__((unused)) bool spx_text_starts_with_v1(
    const char *value, uint64_t value_len, const char *prefix, uint64_t prefix_len
) {
    return prefix_len <= value_len && (prefix_len == UINT64_C(0) || memcmp(value, prefix, (size_t)prefix_len) == 0);
}
static __attribute__((unused)) bool spx_text_contains_v1(
    const char *value, uint64_t value_len, const char *needle, uint64_t needle_len
) {
    if (needle_len == UINT64_C(0)) return true;
    if (needle_len > value_len) return false;
    for (uint64_t offset = UINT64_C(0); offset <= value_len - needle_len; ++offset)
        if (memcmp(value + offset, needle, (size_t)needle_len) == 0) return true;
    return false;
}
static __attribute__((unused)) int64_t spx_text_len_chars_v1(const char *value, uint64_t length) {
    uint64_t count = UINT64_C(0);
    for (uint64_t offset = UINT64_C(0); offset < length; ++offset)
        if ((((const uint8_t *)value)[offset] & UINT8_C(0xc0)) != UINT8_C(0x80)) ++count;
    return (int64_t)count;
}
static __attribute__((unused)) int64_t spx_text_compare_v1(
    const char *a, uint64_t a_len, const char *b, uint64_t b_len
) {
    uint64_t shared = a_len < b_len ? a_len : b_len;
    int order = shared == UINT64_C(0) ? 0 : memcmp(a, b, (size_t)shared);
    if (order != 0) return order < 0 ? -1 : 1;
    return a_len < b_len ? -1 : (a_len > b_len ? 1 : 0);
}
"#;
