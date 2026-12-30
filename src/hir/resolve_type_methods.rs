// Resolution of source types, alone and inside a generic function. Included by
// `resolve_program.rs`, beside the methods that lower a program.
impl<'v, 'p> Resolver<'v, 'p> {
    pub(super) fn resolve_type(&self, ty: &Type, span: Span) -> Result<ResolvedType, Diagnostic> {
        enum Frame<'a> {
            Enter(&'a Type),
            Arguments {
                declaration: DeclarationId,
                arguments: &'a [Type],
                index: usize,
                resolved: Vec<ResolvedType>,
            },
        }
        let mut frames = vec![Frame::Enter(ty)];
        let mut result = None;
        while let Some(frame) = frames.pop() {
            match frame {
                Frame::Enter(Type::Never) => {
                    return Err(hir_error(
                        "compiler-only completion marker cannot be declared",
                    ));
                }
                Frame::Enter(ty @ Type::Function { .. }) => {
                    result = Some(super::function_value::resolve::source_type(ty).ok_or_else(
                        || super::function_value::error("invalid callable signature"),
                    )?)
                }
                Frame::Enter(Type::OnceFunction) => result = Some(ResolvedType::OnceFunction),
                Frame::Enter(Type::OnceFunctionI64) => result = Some(ResolvedType::OnceFunctionI64),
                Frame::Enter(Type::MutFunctionI64) => result = Some(ResolvedType::MutFunctionI64),
                Frame::Enter(Type::OnceFunctionI64Pair) => {
                    result = Some(ResolvedType::OnceFunctionI64Pair)
                }
                Frame::Enter(Type::I64) => result = Some(ResolvedType::I64),
                Frame::Enter(Type::I32) => result = Some(ResolvedType::I32),
                Frame::Enter(Type::U32) => result = Some(ResolvedType::U32),
                Frame::Enter(Type::Char) => result = Some(ResolvedType::Char),
                Frame::Enter(Type::U8) => result = Some(ResolvedType::U8),
                Frame::Enter(Type::Usize) => result = Some(ResolvedType::Usize),
                Frame::Enter(Type::ArrayU8(length)) => {
                    result = Some(ResolvedType::ArrayU8(*length));
                }
                Frame::Enter(Type::F32) => result = Some(ResolvedType::F32),
                Frame::Enter(Type::F64) => result = Some(ResolvedType::F64),
                Frame::Enter(Type::Bool) => result = Some(ResolvedType::Bool),
                Frame::Enter(Type::String) => result = Some(ResolvedType::String),
                Frame::Enter(Type::Bytes) => result = Some(ResolvedType::Bytes),
                Frame::Enter(Type::Str) => result = Some(ResolvedType::Str),
                Frame::Enter(Type::SliceU8) => result = Some(ResolvedType::SliceU8),
                Frame::Enter(Type::StringMap) => result = Some(ResolvedType::StringMap),
                Frame::Enter(Type::Named { name, arguments }) => {
                    let declaration =
                        self.declarations.type_id(name).cloned().ok_or_else(|| {
                            self.error("SPX-H001", format!("unresolved type `{name}`"), span)
                        })?;
                    frames.push(Frame::Arguments {
                        declaration,
                        arguments,
                        index: 0,
                        resolved: Vec::with_capacity(arguments.len()),
                    });
                }
                Frame::Arguments {
                    declaration,
                    arguments,
                    index,
                    mut resolved,
                } => {
                    if index != 0 {
                        resolved.push(result.take().expect("resolved child type retained"));
                    }
                    if let Some(argument) = arguments.get(index) {
                        frames.push(Frame::Arguments {
                            declaration,
                            arguments,
                            index: index + 1,
                            resolved,
                        });
                        frames.push(Frame::Enter(argument));
                    } else {
                        let parameters = self
                            .declarations
                            .type_parameters(&declaration)
                            .ok_or_else(|| {
                                self.error(
                                    "SPX-H006",
                                    format!("type `{declaration}` has no parameter metadata"),
                                    span,
                                )
                            })?;
                        let instance = ResolvedType::Nominal {
                            declaration: declaration.clone(),
                            arguments: resolved.clone(),
                        };
                        let admitted_vec = declaration.as_str() == crate::prelude::VEC_ID
                            && matches!(resolved.as_slice(), [argument]
                            if crate::vec_ops::resolved_vec_element_is_admitted(argument)
                                || crate::hir::owned_leaf_collection::vec_element_admitted(&self.declarations, argument)
                                || crate::hir::owned_record_collection::is_admitted_owned_record_collection_element(
                                    &self.declarations,
                                    argument,
                                ));
                        let admitted_box = declaration.as_str() == crate::prelude::BOX_ID
                            && matches!(resolved.as_slice(), [argument]
                                if crate::box_ops::resolved_box_element_is_admitted(argument));
                        if resolved.len() != parameters.len()
                            || (!crate::iterator_ops::is_iter(&instance) && !crate::iterator_ops::is_step(&instance)
                                && !admitted_vec
                                && !crate::map_ops::is_typed_collection(&instance)
                                && !admitted_box

                && !admitted_owned_byte_prelude_instance(&declaration, &resolved)
                && !crate::ast::ImportResult::container_enabled(self.program, ty)
                                && !crate::hir::type_reachability::is_flat_owned_byte_record(
                                    &self.declarations,
                                    &instance,
                                )
                                && !crate::hir::type_reachability::is_admitted_nested_owned_byte_record(
                                    &self.declarations,
                                    &instance,
                                )
                                && !crate::hir::type_reachability::is_admitted_concrete_owned_byte_variant(
                                    &self.declarations,
                                    &instance,
                                )
                                && !resolved.is_empty()
                                && resolved.iter().any(|argument| {
                                    !crate::hir::variant_argument(&declaration, argument)
                                }))
                        {
                            return Err(self.error(
                                "SPX-H006",
                                format!("type `{declaration}` has invalid concrete arguments"),
                                span,
                            ));
                        }
                        result = Some(ResolvedType::Nominal {
                            declaration,
                            arguments: resolved,
                        });
                    }
                }
            }
        }
        Ok(result.expect("root type resolution produces a value"))
    }

    pub(super) fn resolve_expression_type(
        &self,
        execution: &FunctionExecutionId,
        ty: &Type,
        span: Span,
    ) -> Result<ResolvedType, Diagnostic> {
        if let FunctionExecutionId::Monomorphic(owner) = execution {
            if let Some(function) = self.source_functions_with_id(owner.as_str()).next() {
                return self.resolve_function_type_ref(function, ty, span);
            }
        }
        self.resolve_type(ty, span)
    }

    #[cfg(test)]
    pub(super) fn resolve_function_type(
        &self,
        function: &crate::ast::Function,
        ty: &Type,
        span: Span,
    ) -> Result<ResolvedType, Diagnostic> {
        self.resolve_function_type_ref(&FunctionRef::ordinary(function), ty, span)
    }

    pub(super) fn resolve_function_type_ref(
        &self,
        function: &FunctionRef<'_>,
        ty: &Type,
        span: Span,
    ) -> Result<ResolvedType, Diagnostic> {
        if let Type::Function { parameters, result } = ty {
            return self.resolve_generic_callable_type(function, parameters, result, span);
        }
        let Type::Named { name, arguments } = ty else {
            return self.resolve_type(ty, span);
        };
        if arguments.is_empty() {
            if let Some(index) = function
                .payload()
                .type_parameters
                .iter()
                .position(|parameter| parameter.name == *name)
            {
                return Ok(ResolvedType::TypeParameter {
                    owner: self
                        .declarations
                        .held_identity(&function.payload().stable_id),
                    index: u32::try_from(index).map_err(|_| {
                        self.error(
                            "SPX-H006",
                            format!(
                                "function `{}` type parameter index does not fit u32",
                                function.name()
                            ),
                            span,
                        )
                    })?,
                });
            }
        }
        let declaration = self
            .declarations
            .type_id(name)
            .cloned()
            .ok_or_else(|| self.error("SPX-H001", format!("unresolved type `{name}`"), span))?;
        let resolved = arguments
            .iter()
            .map(|argument| self.resolve_function_type_ref(function, argument, span))
            .collect::<Result<Vec<_>, _>>()?;
        let instance = ResolvedType::Nominal {
            declaration: declaration.clone(),
            arguments: resolved.clone(),
        };
        let owner = self
            .declarations
            .held_identity(&function.payload().stable_id);
        let transparent_vec = crate::vec_ops::source_wrapper_ref(self.program, function).is_some()
            && declaration.as_str() == crate::prelude::VEC_ID
            && matches!(resolved.as_slice(),
                [ResolvedType::TypeParameter { owner: parameter_owner, index: 0 }]
                    if parameter_owner == &owner);
        let specialized_vec_wrapper =
            crate::vec_ops::wrapper_by_id(function.payload().stable_id.as_str()).is_some()
                && declaration.as_str() == crate::prelude::VEC_ID
                && matches!(resolved.as_slice(), [argument]
                if crate::vec_ops::resolved_element_is_admitted(argument));
        let transparent_box = crate::box_ops::source_wrapper_ref(self.program, function).is_some()
            && declaration.as_str() == crate::prelude::BOX_ID
            && matches!(resolved.as_slice(),[ResolvedType::TypeParameter{owner:parameter_owner,index:0}] if parameter_owner==&owner);
        let specialized_box_wrapper = crate::box_ops::wrapper_by_id(
            function.payload().stable_id.as_str(),
        )
        .is_some()
            && declaration.as_str() == crate::prelude::BOX_ID
            && matches!(resolved.as_slice(),[argument] if crate::box_ops::resolved_element_is_admitted(argument));
        let owned_record_vec =
            super::owned_record_collection::is_owned_record_vec_type(&self.declarations, &instance);
        if self
            .declarations
            .type_parameters(&declaration)
            .is_none_or(|parameters| parameters.len() != resolved.len())
            || (!crate::iterator_ops::is_iter(&instance)
                && !crate::iterator_ops::is_step(&instance)
                && !owned_record_vec
                && !crate::vec_ops::resolved_copy_vec(&instance)
                && !crate::map_ops::is_collection(&instance)
                && !super::owned_leaf_collection::is_copy_or_leaf_vec(
                    &self.declarations,
                    &instance,
                )
                && !transparent_vec
                && !specialized_vec_wrapper
                && !transparent_box
                && !specialized_box_wrapper
                && !super::generic_collection::slot(
                    &instance,
                    &owner,
                    function.payload().type_parameters.len(),
                )
                && !super::generic_variant::slot(
                    &self.declarations,
                    &instance,
                    &owner,
                    function.payload().type_parameters.len(),
                )
                && !super::copy_record_collection::match_slot(
                    &self.declarations, &instance, &owner, function.payload().type_parameters.len(),
                )
                && !super::generic_result::option_slot(
                    &instance,
                    &owner,
                    function.payload().type_parameters.len(),
                )
                && !super::generic_result::slot(
                    &instance,
                    &owner,
                    function.payload().type_parameters.len(),
                )
                && !admitted_owned_byte_prelude_instance(&declaration, &resolved)
                && !crate::ast::ImportResult::container_enabled(self.program, ty)
                && !super::type_reachability::is_flat_owned_byte_record(
                    &self.declarations,
                    &instance,
                )
                && !super::type_reachability::is_admitted_nested_owned_byte_record(
                    &self.declarations,
                    &instance,
                )
                && !super::type_reachability::is_nested_owned_byte_record_template(
                    &self.declarations,
                    &instance,
                    &owner,
                    function.payload().type_parameters.len(),
                )
                && !super::type_reachability::is_admitted_concrete_owned_byte_variant(
                    &self.declarations,
                    &instance,
                )
                && !resolved.is_empty()
                && resolved
                    .iter()
                    .any(|argument| !crate::hir::variant_argument(&declaration, argument)))
        {
            return Err(self.error(
                "SPX-H006",
                format!("type `{declaration}` has invalid generic function arguments"),
                span,
            ));
        }
        Ok(instance)
    }
}
