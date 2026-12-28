//! Types without a name of their own, and function values: a function that is
//! named as a value, a closure, and a call through a local name. Also `yield`.
use super::*;
use hir::{ResolvedExprKind as R, ResolvedType};

type Checked<T> = Result<T, Vec<Diagnostic>>;

/// A scalar type or a function type. The names inside a function type are
/// those of type parameters and, if the language admits them, of types.
#[allow(clippy::too_many_arguments)]
pub(super) fn collect_type(
    program: &Program,
    source: &Type,
    resolved: &ResolvedType,
    tokens: &[crate::lexer::Token],
    cursor: &mut usize,
    end: usize,
    owner: Option<&str>,
    declaration_index: &BTreeMap<String, usize>,
    import_index: &BTreeMap<(String, ModuleUseKind, String, String), usize>,
    declarations: &mut [WorkspaceOperationDeclaration],
    imports: &mut [WorkspaceOperationImport],
) -> Checked<()> {
    use ResolvedType as T;
    let (parts, resolved_parts) = match (source, resolved) {
        (Type::I64, T::I64)
        | (Type::I32, T::I32)
        | (Type::U32, T::U32)
        | (Type::Char, T::Char)
        | (Type::U8, T::U8)
        | (Type::Usize, T::Usize)
        | (Type::F32, T::F32)
        | (Type::F64, T::F64)
        | (Type::Bool, T::Bool)
        | (Type::String, T::String)
        | (Type::Bytes, T::Bytes)
        | (Type::Str, T::Str)
        | (Type::SliceU8, T::SliceU8)
        | (Type::StringMap, T::StringMap)
        | (Type::Never, T::Never)
        | (Type::OnceFunction, T::OnceFunction)
        | (Type::OnceFunctionI64, T::OnceFunctionI64)
        | (Type::OnceFunctionI64Pair, T::OnceFunctionI64Pair)
        | (Type::MutFunctionI64, T::MutFunctionI64) => return Ok(()),
        (Type::ArrayU8(left), T::ArrayU8(right)) if left == right => return Ok(()),
        (
            Type::Function { parameters, result },
            T::Function {
                parameters: resolved_parameters,
                result: resolved_result,
            },
        ) if parameters.len() == resolved_parameters.len() => (
            parameters.iter().chain([&**result]),
            resolved_parameters.iter().chain([&**resolved_result]),
        ),
        _ => return Err(operation_sidecar_disagreement()),
    };
    parts
        .zip(resolved_parts)
        .try_for_each(|(part, resolved_part)| {
            collect_operation_type_occurrences(
                program,
                part,
                resolved_part,
                tokens,
                cursor,
                end,
                owner,
                declaration_index,
                import_index,
                declarations,
                imports,
            )
        })
}

/// A function value or its call, or a `yield`. Each other pair is `None`.
#[allow(clippy::too_many_arguments)]
pub(super) fn collect(
    program: &Program,
    source: &Expr,
    resolved: &hir::ResolvedExpr,
    tokens: &[crate::lexer::Token],
    owner: &str,
    declaration_index: &BTreeMap<String, usize>,
    import_index: &BTreeMap<(String, ModuleUseKind, String, String), usize>,
    declarations: &mut [WorkspaceOperationDeclaration],
    imports: &mut [WorkspaceOperationImport],
) -> Option<Checked<()>> {
    match (&source.kind, &resolved.kind) {
        (ExprKind::Var(name), R::FunctionReference { target }) => Some(
            find_identifier_token(tokens, name, source.span.start, source.span.end).and_then(
                |span| {
                    push_bound_operation_occurrence(
                        program,
                        target.as_str(),
                        ModuleUseKind::Function,
                        span,
                        Some(owner),
                        declaration_index,
                        import_index,
                        declarations,
                        imports,
                    )
                },
            ),
        ),
        // A function that yields does it once, so its clause is read here too.
        (ExprKind::Yield { request }, R::Yield { request: checked }) => {
            let mut functions = program.functions.iter().chain(classes::methods(program));
            let Some((clause, end)) = functions
                .find(|function| function.stable_id == owner)
                .and_then(|function| Some((function.yields.as_ref()?, function.body.span.start)))
            else {
                return Some(Err(operation_sidecar_disagreement()));
            };
            let mut cursor = clause.span.start;
            let types = [
                (&clause.request_type, &checked.ty),
                (&clause.response_type, &resolved.ty),
            ];
            let types = types.into_iter().try_for_each(|(ty, resolved_ty)| {
                collect_operation_type_occurrences(
                    program,
                    ty,
                    resolved_ty,
                    tokens,
                    &mut cursor,
                    end,
                    Some(owner),
                    declaration_index,
                    import_index,
                    declarations,
                    imports,
                )
            });
            Some(types.and_then(|()| {
                collect_operation_expr_occurrences(
                    program,
                    request,
                    checked,
                    tokens,
                    owner,
                    declaration_index,
                    import_index,
                    declarations,
                    imports,
                )
            }))
        }
        // The callee is a local name, which has no declaration to follow.
        (
            ExprKind::Call {
                type_arguments,
                args,
                ..
            },
            R::Invoke {
                callable,
                args: resolved_args,
            },
        ) => {
            let local = matches!(&callable.kind, R::Place(place) if place.projections.is_empty());
            if !local || !type_arguments.is_empty() || args.len() != resolved_args.len() {
                return Some(Err(operation_sidecar_disagreement()));
            }
            Some(
                args.iter()
                    .zip(resolved_args)
                    .try_for_each(|(argument, resolved_argument)| {
                        collect_operation_expr_occurrences(
                            program,
                            argument,
                            resolved_argument,
                            tokens,
                            owner,
                            declaration_index,
                            import_index,
                            declarations,
                            imports,
                        )
                    }),
            )
        }
        // The captures are reads that the body has the text of.
        (
            ExprKind::Closure {
                params,
                return_type,
                body,
                ..
            },
            R::Closure {
                parameters,
                body: resolved_body,
                ..
            },
        ) => {
            let result = match &resolved.ty {
                ResolvedType::Function { result, .. } => &**result,
                ty if ty.is_once_function() || ty.is_mut_function() => &ResolvedType::I64,
                _ => return Some(Err(operation_sidecar_disagreement())),
            };
            if params.len() != parameters.len() {
                return Some(Err(operation_sidecar_disagreement()));
            }
            let mut cursor = source.span.start;
            let types = params
                .iter()
                .map(|parameter| &parameter.ty)
                .zip(parameters.iter().map(|parameter| &parameter.ty))
                .chain([(return_type, result)])
                .try_for_each(|(ty, resolved_ty)| {
                    collect_operation_type_occurrences(
                        program,
                        ty,
                        resolved_ty,
                        tokens,
                        &mut cursor,
                        body.span.start,
                        Some(owner),
                        declaration_index,
                        import_index,
                        declarations,
                        imports,
                    )
                });
            if let Err(error) = types {
                return Some(Err(error));
            }
            Some(collect_operation_expr_occurrences(
                program,
                body,
                resolved_body,
                tokens,
                owner,
                declaration_index,
                import_index,
                declarations,
                imports,
            ))
        }
        _ => None,
    }
}
