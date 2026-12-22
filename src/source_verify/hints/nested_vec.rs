//! Which operation reads or stores a row of a nested vector.
use super::super::diagnostics::error;
use crate::ast::program_source::ProgramSource;
use crate::ast::{Span, Type};
use crate::diagnostic::Diagnostic;

/// A vector operation on rows that reads or orders them another way.
pub(super) fn element(
    program: &dyn ProgramSource,
    name: &str,
    op: crate::vec_ops::VecOp,
    type_arguments: &[Type],
    values: &str,
    span: Span,
) -> Option<Diagnostic> {
    use crate::vec_ops::VecOp;
    let [element] = type_arguments else {
        return None;
    };
    let (message, help) = if crate::vec_ops::ast_copy_vec(element) {
        let row = element.to_string();
        match op {
            VecOp::Get => (
                format!("vector operation `{name}` reads Copy elements only, not a `{row}` row"),
                format!(
                    "read one cell with `vec_cell<{row}>({values}, row, column)`; for an owned \
                     copy of the row write `vec_clone_at<{row}>({values}, row)`"
                ),
            ),
            VecOp::Set => (
                format!("vector operation `{name}` stores Copy elements only, not a `{row}` row"),
                format!("replace a whole row with `vec_replace<{row}>({values}, row, new_row)`"),
            ),
            VecOp::ReserveExact => (
                format!("vector operation `{name}` admits Copy elements only, not a `{row}` row"),
                format!("reserve more rows with `vec_reserve_owned<{row}>({values}, additional)`"),
            ),
            _ => return None,
        }
    } else if matches!(op, VecOp::Cell | VecOp::RowLen)
        && crate::vec_ops::ast_element_is_admitted(element)
    {
        let cell = element.to_string();
        (
            format!("vector operation `{name}` takes the row type, not the cell type `{cell}`"),
            format!("write `{name}<Vec<{cell}>>(...)` on a `Vec<Vec<{cell}>>`"),
        )
    } else if matches!(element, Type::Named { name, .. } if name == "Vec") {
        (
            format!("vector operation `{name}` requires one explicit admitted type argument"),
            "a nested vector is `Vec<Vec<T>>` for one Copy scalar `T`; for deeper or owned \
             rows keep one flat `Vec` and compute the index"
                .to_owned(),
        )
    } else {
        return None;
    };
    Some(error(program, "SPX-T281", message, span).with_help(help))
}
