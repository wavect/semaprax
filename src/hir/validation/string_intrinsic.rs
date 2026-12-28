//! Authored/retained declarations cannot impersonate reserved String operations.
use super::*;

pub(super) fn reject_reserved_identities(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    for declaration in program.declarations.declarations() {
        if declaration.id.as_str() == crate::literal_format::ID
            || crate::string_ops::by_id(declaration.id.as_str()).is_some()
            || (declaration.kind == DeclarationKind::Function
                && (declaration.name == crate::literal_format::NAME
                    || crate::string_ops::by_call(&declaration.name, 0).is_some()))
        {
            return Err(hir_error(format!(
                "resolved {:?} declaration `{}` aliases a compiler-owned string operation",
                declaration.kind, declaration.id
            )));
        }
    }
    for function in program.functions.iter().chain(
        program
            .function_instances
            .iter()
            .map(|instance| &instance.function),
    ) {
        reject_function(&function.id, &function.name, function.params.len())?;
    }
    for template in &program.function_templates {
        reject_function(&template.id, &template.name, template.params.len())?;
    }
    Ok(())
}

fn reject_function(id: &DeclarationId, name: &str, arity: usize) -> Result<(), Diagnostic> {
    if id.as_str() == crate::literal_format::ID
        || name == crate::literal_format::NAME
        || crate::string_ops::by_id(id.as_str()).is_some()
        || crate::string_ops::by_call(name, arity).is_some()
    {
        return Err(hir_error(format!(
            "resolved function `{id}` aliases a compiler-owned string operation"
        )));
    }
    Ok(())
}

pub(super) fn take_shape(expression: &ResolvedExpr, allow_moves: bool) -> Result<(), Diagnostic> {
    if matches!(&expression.kind, ResolvedExprKind::Call { callee, .. } if callee.as_str() == crate::string_ops::take::ID)
        && (!allow_moves || crate::string_ops::take::operand(expression).is_none())
    {
        return Err(hir_error(
            "string_take requires an available named owned String outside contracts",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
