//! Cleanup-plan synthetic-call handling for compiler-owned bounded Box.

use crate::diagnostic::Diagnostic;
use crate::hir::{ExpressionId, ResolvedParam, ResolvedType};

use super::plan_error;

pub(super) fn stream_eof_params(
    has_instance: bool,
    argument_count: usize,
    type_arguments: &[ResolvedType],
) -> Result<Vec<ResolvedParam>, Diagnostic> {
    if has_instance || argument_count != 1 || !type_arguments.is_empty() {
        return Err(plan_error(
            "cleanup streaming EOF call has inconsistent shape",
        ));
    }
    Ok(crate::stdin_stream_ops::PureOp::Eof.resolved_params())
}

pub(super) fn resolved_params(
    op: crate::box_ops::BoxOp,
    has_instance: bool,
    argument_count: usize,
    type_arguments: &[ResolvedType],
    expression: &ExpressionId,
) -> Result<Vec<ResolvedParam>, Diagnostic> {
    if has_instance
        || argument_count != 1
        || !matches!(type_arguments, [element] if crate::box_ops::resolved_operation_element_is_admitted(op, element))
    {
        return Err(plan_error(format!(
            "cleanup bounded Box call `{expression}` has inconsistent shape"
        )));
    }
    Ok(crate::box_ops::resolved_params(op, &type_arguments[0]))
}
