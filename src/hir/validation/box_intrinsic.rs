//! Validation-only authentication of compiler-owned `Box<T>` calls.
use super::*;
pub(super) fn reject_reserved_identities(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    super::vec_intrinsic::reject_reserved_identities(program)?;
    crate::iterator_ops::validate_declarations(program)?;
    crate::list_ops::validate_declarations(program)?;
    crate::map_ops::validate_declarations(program)?;
    for declaration in program.declarations.declarations() {
        if crate::map_ops::is_reserved_operation_id(declaration.id.as_str())
            || crate::map_ops::by_name(&declaration.name).is_some()
            || crate::list_ops::by_id(declaration.id.as_str()).is_some()
            || crate::list_ops::by_name(&declaration.name).is_some()
            || crate::iterator_ops::by_id(declaration.id.as_str()).is_some()
            || crate::iterator_ops::by_name(&declaration.name).is_some()
            || crate::box_ops::by_id(declaration.id.as_str()).is_some()
            || crate::box_ops::by_name(&declaration.name).is_some()
        {
            return Err(hir_error(format!(
                "resolved {:?} declaration `{}` aliases a compiler-owned box operation",
                declaration.kind, declaration.id
            )));
        }
    }
    for function in &program.functions {
        reject_function(function)?;
    }
    for template in &program.function_templates {
        if crate::map_ops::is_reserved_operation_id(template.id.as_str())
            || crate::map_ops::by_name(&template.name).is_some()
            || crate::list_ops::by_id(template.id.as_str()).is_some()
            || crate::list_ops::by_name(&template.name).is_some()
            || crate::iterator_ops::by_id(template.id.as_str()).is_some()
            || crate::iterator_ops::by_name(&template.name).is_some()
            || crate::box_ops::by_id(template.id.as_str()).is_some()
            || crate::box_ops::by_name(&template.name).is_some()
        {
            return Err(hir_error(format!(
                "resolved function template `{}` aliases a compiler-owned box operation",
                template.id
            )));
        }
    }
    for instance in &program.function_instances {
        reject_function(&instance.function)?;
    }
    Ok(())
}
pub(super) fn authenticate_owned_wrapper(
    program: &ResolvedProgram,
    template: &ResolvedFunctionTemplate,
) -> Result<bool, Diagnostic> {
    Ok(
        super::generic_template::authenticate_vec_wrapper(program, template)?.is_some()
            || super::generic_template::authenticate_box_wrapper(program, template)?.is_some(),
    )
}
fn reject_function(function: &ResolvedFunction) -> Result<(), Diagnostic> {
    if crate::map_ops::is_reserved_operation_id(function.id.as_str())
        || crate::map_ops::by_name(&function.name).is_some()
        || crate::list_ops::by_id(function.id.as_str()).is_some()
        || crate::list_ops::by_name(&function.name).is_some()
        || crate::iterator_ops::by_id(function.id.as_str()).is_some()
        || crate::iterator_ops::by_name(&function.name).is_some()
        || crate::box_ops::by_id(function.id.as_str()).is_some()
        || crate::box_ops::by_name(&function.name).is_some()
    {
        return Err(hir_error(format!(
            "resolved function `{}` aliases a compiler-owned box operation",
            function.id
        )));
    }
    Ok(())
}
pub(super) fn is_call(callee: &DeclarationId, instance: &Option<FunctionInstanceId>) -> bool {
    (instance.is_none() && crate::map_ops::by_id(callee.as_str()).is_some())
        || (instance.is_none() && callee.as_str() == crate::stdin_stream_ops::EOF_ID)
        || super::vec_intrinsic::is_call(callee, instance)
        || (instance.is_none()
            && (crate::box_ops::by_id(callee.as_str()).is_some()
                || crate::iterator_ops::by_id(callee.as_str()).is_some()))
        || (instance.is_none() && crate::list_ops::by_id(callee.as_str()).is_some())
}
pub(super) fn is_intrinsic_id(callee: &DeclarationId) -> bool {
    crate::map_ops::by_id(callee.as_str()).is_some()
        || crate::stdin_stream_ops::pure_by_id(callee.as_str()).is_some()
        || crate::list_ops::by_id(callee.as_str()).is_some()
        || crate::iterator_ops::by_id(callee.as_str()).is_some()
        || crate::vec_ops::by_id(callee.as_str()).is_some()
        || crate::box_ops::by_id(callee.as_str()).is_some()
}
pub(super) fn is_type(
    declarations: &DeclarationIndex,
    declaration: &DeclarationId,
    arguments: &[ResolvedType],
) -> bool {
    crate::map_ops::is_typed_collection(&ResolvedType::Nominal {
        declaration: declaration.clone(),
        arguments: arguments.to_vec(),
    }) || (matches!(
        declaration.as_str(),
        crate::list_ops::LIST_ID | crate::list_ops::STEP_ID
    ) && arguments == [ResolvedType::I64])
        || (matches!(
            declaration.as_str(),
            crate::iterator_ops::ITER_ID | crate::iterator_ops::STEP_ID
        ) && matches!(arguments,[element]
            if crate::iterator_ops::resolved_element_is_admitted_in(declarations, element)))
        || super::vec_intrinsic::is_type(declarations, declaration, arguments)
        || (declaration.as_str() == crate::prelude::BOX_ID
            && matches!(arguments, [element] if crate::box_ops::resolved_box_element_is_admitted(element)))
}
impl super::HirValidator<'_> {
    /// The compiler-owned intrinsic signature for one already-resolved call,
    /// re-derived from this validator's own program facts.
    pub(super) fn intrinsic_signature(
        &self,
        callee: &DeclarationId,
        type_arguments: &[ResolvedType],
        instance: &Option<FunctionInstanceId>,
        args: &[ResolvedExpr],
    ) -> Result<Option<(Vec<ResolvedParam>, ResolvedType)>, Diagnostic> {
        signature(
            &self.program.declarations,
            callee,
            type_arguments,
            instance,
            args,
        )
    }
}

pub(super) fn signature(
    declarations: &DeclarationIndex,
    callee: &DeclarationId,
    type_arguments: &[ResolvedType],
    instance: &Option<FunctionInstanceId>,
    args: &[ResolvedExpr],
) -> Result<Option<(Vec<ResolvedParam>, ResolvedType)>, Diagnostic> {
    if let Some(op) = crate::map_ops::by_id(callee.as_str()) {
        let signature = op
            .resolved_signature(type_arguments)
            .ok_or_else(|| hir_error("invalid typed collection signature"))?;
        if instance.is_some() || args.len() != signature.0.len() {
            return Err(hir_error("invalid typed collection call shape"));
        }
        return Ok(Some(signature));
    }
    if let Some(op) = crate::stdin_stream_ops::pure_by_id(callee.as_str()) {
        if op != crate::stdin_stream_ops::PureOp::Eof
            || instance.is_some()
            || !type_arguments.is_empty()
            || args.len() != 1
        {
            return Err(hir_error("invalid streaming stdin inspection call shape"));
        }
        return Ok(Some((op.resolved_params(), op.result())));
    }
    if let Some(signature) =
        super::vec_intrinsic::signature(declarations, callee, type_arguments, instance, args)?
    {
        return Ok(Some(signature));
    }
    if let Some(op) = crate::list_ops::by_id(callee.as_str()) {
        let signature = op.resolved_signature(type_arguments).filter(|_| {
            instance.is_none()
                && args.len() == op.argument_count()
                && type_arguments
                    .iter()
                    .all(|ty| crate::recursive_variants::is_node(declarations, ty))
        });
        return signature
            .map(Some)
            .ok_or_else(|| hir_error("invalid immutable list operation call shape"));
    }
    if let Some(op) = crate::iterator_ops::by_id(callee.as_str()) {
        if instance.is_some()
            || !matches!(type_arguments,[element]
                if crate::iterator_ops::resolved_element_is_admitted_in(declarations, element))
            || args.len() != 1
        {
            return Err(hir_error("invalid iterator operation call shape"));
        }
        return Ok(Some((
            crate::iterator_ops::resolved_params(op, &type_arguments[0]),
            op.resolved_return_type(&type_arguments[0]),
        )));
    }
    let Some(op) = crate::box_ops::by_id(callee.as_str()) else {
        return Ok(None);
    };
    if instance.is_some()
        || !matches!(type_arguments, [element] if crate::box_ops::resolved_operation_element_is_admitted(op, element))
        || args.len() != 1
    {
        return Err(hir_error("invalid box operation call shape"));
    }
    Ok(Some((
        crate::box_ops::resolved_params(op, &type_arguments[0]),
        op.resolved_return_type(&type_arguments[0]),
    )))
}
