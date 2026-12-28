//! Independent source signature; the last literal is metadata, never an owner.
use super::type_table::TypeTable;
use crate::ast::{Expr, ExprKind, Type};
pub(super) fn field_type(
    types: &TypeTable<'_>,
    type_arguments: &[Type],
    args: &[Expr],
) -> Option<Type> {
    let [Type::Named { name, arguments }] = type_arguments else {
        return None;
    };
    let [_, _, _, literal] = args else {
        return None;
    };
    let ExprKind::String(name_field) = &literal.kind else {
        return None;
    };
    if !arguments.is_empty() {
        return None;
    }
    let declaration = types.declaration(name)?;
    crate::vec_ops::field_update::validate_source(declaration, name_field)?;
    let crate::ast::TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return None;
    };
    Some(fields.iter().find(|f| f.name == *name_field)?.ty.clone())
}

pub(super) fn prepare(
    types: &TypeTable<'_>,
    current: &crate::ast::Function,
    expression: &Expr,
    program: &dyn crate::ast::program_source::ProgramSource,
) -> Result<Option<Type>, crate::diagnostic::Diagnostic> {
    let ExprKind::Call {
        name,
        type_arguments,
        args,
    } = &expression.kind
    else {
        return Ok(None);
    };
    let span = expression.span;
    if name != crate::vec_ops::field_update::NAME {
        return Ok(None);
    }
    if !current.type_parameters.is_empty() {
        return Err(super::diagnostics::error(
            program,
            "SPX-T320",
            crate::vec_ops::field_update::SHAPE,
            span,
        ));
    }
    // A write in place would not be checked, so it is refused by the clause.
    if let [element @ Type::Named { name, .. }] = type_arguments.as_slice() {
        let stated = types
            .declaration(name)
            .and_then(|declaration| declaration.invariants().first());
        if let Some(clause) = stated {
            return Err(super::diagnostics::error(
                program,
                "SPX-T320",
                format!(
                    "record `{element}` states `requires {}`, so no field of it is written in \
                     place: the write would not be checked",
                    crate::format::expr(clause, 0)
                ),
                span,
            )
            .with_help(format!(
                "build the new record, `{element} {{ … }}`, which is checked, and put it in \
                 the vector, or remove the `requires`"
            )));
        }
    }
    field_type(types, type_arguments, args)
        .map(Some)
        .ok_or_else(|| {
            super::diagnostics::error(
                program,
                "SPX-T320",
                crate::vec_ops::field_update::SHAPE,
                span,
            )
            .with_help(match type_arguments.as_slice() {
                [element] => format!(
                    "record `{element}` and each of its fields need an `@id`, at most 8 fields and \
                     no invariant, and the field holds a scalar"
                ),
                _ => "name the record: `vec_update_field<Sale>(sales, index, value, \"count\")`"
                    .to_owned(),
            })
        })
}
pub(super) fn params(
    op: crate::vec_ops::VecOp,
    element: &Type,
    owned_element: bool,
    field: Option<&Type>,
) -> Vec<crate::ast::Param> {
    let mut params = crate::vec_ops::ast_params_with_owned_element(op, element, owned_element);
    if let Some(field) = field {
        params[2].ty = field.clone();
    }
    params
}
