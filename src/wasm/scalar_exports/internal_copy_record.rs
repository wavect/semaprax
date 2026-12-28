//! Copy records, classes and two-case variants behind the frozen scalar
//! ABI. Their values stay in the module: every selected export still takes and
//! returns scalars alone.
use super::*;
use crate::ast::Span;

/// Whether every authored type fits the internal Copy profile. The whole program
/// then uses this profile, and no generic owned record is present.
pub(super) fn selected(program: &ResolvedProgram) -> bool {
    authored_types(program).all(|declaration| {
        let ty = ResolvedType::Nominal {
            declaration: declaration.id.clone(),
            arguments: Vec::new(),
        };
        admitted_type(program, &ty)
    })
}

pub(super) fn authored_types(
    program: &ResolvedProgram,
) -> impl Iterator<Item = &hir::ResolvedTypeDeclaration> {
    program.types.iter().filter(|declaration| {
        program
            .declarations
            .declaration(&declaration.id)
            .is_none_or(|item| item.identity_origin != IdentityOrigin::CompilerOwned)
    })
}

pub(super) fn admitted_type(program: &ResolvedProgram, ty: &ResolvedType) -> bool {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    let index = &program.declarations;
    arguments.is_empty()
        && index.declaration(declaration).is_some_and(|item| {
            item.identity_origin != IdentityOrigin::CompilerOwned
                && match item.kind {
                    hir::DeclarationKind::Record | hir::DeclarationKind::Class => true,
                    hir::DeclarationKind::Variant => {
                        // An authored equivalent of Option<S>, in either declaration order.
                        let Some([a, b]) = index.variant_cases(declaration) else {
                            return false;
                        };
                        matches!((a.fields.as_slice(), b.fields.as_slice()),
                            ([], [field]) | ([field], []) if internal_scalar_type(&field.ty))
                    }
                    _ => false,
                }
        })
        && index
            .type_parameters(declaration)
            .is_some_and(|parameters| parameters.is_empty())
        && index.type_facts(ty).is_some_and(|facts| {
            facts.copy && facts.sized && !facts.needs_drop && !facts.contains_resource
        })
}

/// A by-value match on an admitted scalar, record or variant.
pub(super) fn selects_copy_value(
    program: &ResolvedProgram,
    mode: hir::ResolvedMatchMode,
    scrutinee: &ResolvedExpr,
    arms: &[hir::ResolvedMatchArm],
) -> bool {
    use hir::ResolvedMatchPattern as Pattern;
    let scalar = internal_scalar_type(&scrutinee.ty);
    let variant = internal_copy_variant(program, &scrutinee.ty);
    mode == hir::ResolvedMatchMode::Value
        && arms.iter().all(|arm| match &arm.pattern {
            Pattern::Literal(_) | Pattern::Binding(_) | Pattern::Or(_) => scalar,
            Pattern::Wildcard => true,
            Pattern::Record { .. } => !scalar && !variant,
            Pattern::Variant { .. } => variant,
        })
}

struct Body<'a> {
    program: &'a ResolvedProgram,
    function: &'a DeclarationId,
}

impl Body<'_> {
    fn refuse(
        &self,
        span: Span,
        what: impl std::fmt::Display,
        rewrite: &'static str,
    ) -> Diagnostic {
        admission(format!(
            "Public Scalar Export Profile v1 function `{}` {what}",
            self.function
        ))
        .with_help(rewrite)
        .placed(span)
    }

    fn value(
        &self,
        ty: &ResolvedType,
        ownership: OwnershipMode,
        span: Span,
    ) -> Result<(), Diagnostic> {
        if ownership == OwnershipMode::Value
            && (internal_value_type(ty) || admitted_type(self.program, ty))
        {
            return Ok(());
        }
        Err(self.refuse(
            span,
            format_args!("uses a value of type `{}`", words::type_text(self.program, ty)),
            "a web export may use Copy scalars, `Option` and `Result` of Copy scalars, and records \
             and classes of Copy scalars, or a two-case variant with one empty case and one \
             scalar field in the other; keep other values outside the export and `main`",
        ))
    }

    /// The scrutinee and the arm values are children that `expression` visits.
    fn selection(
        &self,
        mode: hir::ResolvedMatchMode,
        scrutinee: &ResolvedExpr,
        arms: &[hir::ResolvedMatchArm],
    ) -> Result<(), Diagnostic> {
        if selects_copy_value(self.program, mode, scrutinee, arms) {
            return Ok(());
        }
        Err(self.refuse(
            scrutinee.span,
            "requires a by-value match on a scalar or an admitted Copy record or variant",
            "match on a scalar, for example on one field of the record",
        ))
    }

    fn expression(&self, root: &ResolvedExpr) -> Result<(), Diagnostic> {
        let mut pending = vec![root];
        while let Some(expression) = pending.pop() {
            // A completion has no value; prepare() validated the HIR before.
            let completes = expression.ty == ResolvedType::Never
                && matches!(
                    expression.kind,
                    ResolvedExprKind::LexicalExit { .. }
                        | ResolvedExprKind::Block { .. }
                        | ResolvedExprKind::If { .. }
                        | ResolvedExprKind::Match { .. }
                );
            if !completes {
                self.value(&expression.ty, expression.ownership, expression.span)?;
            }
            match &expression.kind {
                ResolvedExprKind::Int(_)
                | ResolvedExprKind::Int32(_)
                | ResolvedExprKind::Char(_)
                | ResolvedExprKind::Uint8(_)
                | ResolvedExprKind::Uint32(_)
                | ResolvedExprKind::Usize(_)
                | ResolvedExprKind::Float32(_)
                | ResolvedExprKind::Float64(_)
                | ResolvedExprKind::Bool(_)
                | ResolvedExprKind::Place(_)
                | ResolvedExprKind::Unary { .. }
                | ResolvedExprKind::Binary { .. }
                | ResolvedExprKind::If { .. }
                | ResolvedExprKind::LexicalExit { .. }
                | ResolvedExprKind::ConstructRecord { .. }
                | ResolvedExprKind::ConstructVariant { .. }
                | ResolvedExprKind::Try { .. }
                | ResolvedExprKind::TryOption { .. }
                | ResolvedExprKind::UpdateRecord { .. }
                | ResolvedExprKind::Project { .. }
                | ResolvedExprKind::Upcast { .. } => {}
                ResolvedExprKind::Call {
                    type_arguments,
                    instance,
                    ..
                } => {
                    if !type_arguments.is_empty() || instance.is_some() {
                        return Err(self.refuse(
                            expression.span,
                            "calls a generic function",
                            "call a function whose parameters have the concrete types",
                        ));
                    }
                }
                ResolvedExprKind::Block { statements, .. } => {
                    for statement in statements {
                        if let ResolvedStatement::Let { binding, .. } = statement {
                            self.value(&binding.ty, binding.ownership, binding.span)?;
                        }
                    }
                }
                ResolvedExprKind::Match {
                    mode,
                    scrutinee,
                    arms,
                } => self.selection(*mode, scrutinee, arms)?,
                _ => {
                    return Err(self.refuse(
                        expression.span,
                        format_args!(
                            "contains {}, which a web export does not take",
                            words::form(self.program, expression)
                        ),
                        "keep it in a function that no export and no `main` reaches",
                    ));
                }
            }
            hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
        }
        Ok(())
    }
}

/// The functions that Record Invariants v1 derives have no authored identity.
fn is_invariant_function(program: &ResolvedProgram, function: &ResolvedFunction) -> bool {
    let id = function.id.as_str();
    id.strip_suffix("#invariant")
        .or_else(|| id.strip_suffix("#check"))
        .is_some_and(|record| {
            program.types.iter().any(|item| {
                item.id.as_str() == record
                    && !matches!(item.kind, hir::ResolvedTypeDeclarationKind::Variant { .. })
            })
        })
}

pub(super) fn validate_function(
    program: &ResolvedProgram,
    function: &ResolvedFunction,
) -> Result<(), Diagnostic> {
    let body = Body {
        program,
        function: &function.id,
    };
    if !is_invariant_function(program, function) {
        let origin = program.declarations.declaration(&function.id);
        if origin.is_none_or(|item| item.identity_origin != IdentityOrigin::Explicit) {
            return Err(body.refuse(
                function.span,
                "must have an explicit stable identity",
                "write `@id(\"..\")` before the function or method",
            ));
        }
        if function.params.len() > MAX_PARAMETERS {
            return Err(capacity(format!(
                "Public Scalar Export Profile v1 function `{}` exceeds the {MAX_PARAMETERS}-parameter limit",
                function.id
            ))
            .with_help(MANY_PARAMETERS)
            .placed(function.span));
        }
    }
    if !function.effects.is_empty() {
        return Err(body.refuse(
            function.span,
            "declares effects",
            "keep effects in functions that no export and no `main` reaches",
        ));
    }
    for parameter in &function.params {
        body.value(&parameter.ty, parameter.ownership, parameter.span)?;
    }
    body.value(&function.return_type, OwnershipMode::Value, function.span)?;
    for root in function
        .requires
        .iter()
        .chain(std::iter::once(&function.body))
        .chain(&function.ensures)
    {
        body.expression(root)?;
    }
    Ok(())
}

/// Name the declaration that keeps a program out of this profile, and a
/// function that reaches it.
pub(super) fn explain(program: &ResolvedProgram, refusal: Diagnostic) -> Diagnostic {
    let excluded = |declaration: &&hir::ResolvedTypeDeclaration| {
        let ty = ResolvedType::Nominal {
            declaration: declaration.id.clone(),
            arguments: Vec::new(),
        };
        declaration.type_parameters.is_empty() && !admitted_type(program, &ty)
    };
    let offender = authored_types(program).find(excluded).or_else(|| {
        authored_types(program).find(|declaration| declaration.type_parameters.is_empty())
    });
    let Some(declaration) = offender else {
        return refusal;
    };
    let (kind, rewrite) = match &declaration.kind {
        hir::ResolvedTypeDeclarationKind::Resource { .. } => {
            ("resource", "keep resources out of web exports")
        }
        hir::ResolvedTypeDeclarationKind::Variant { .. } => (
            "variant",
            "use a scalar code or a record of Copy scalars instead",
        ),
        _ if excluded(&declaration) => (
            "record or class",
            "use only members that are Copy scalars or records of them",
        ),
        _ => (
            "record or class",
            "do not combine it with a generic record or function in one export",
        ),
    };
    let user = program
        .functions
        .iter()
        .find(|function| hir::authored_nominal_declarations(function).contains(&declaration.id));
    let user = user.map_or_else(String::new, |function| {
        format!(" is reached through function `{}`", function.id)
    });
    refusal
        .with_help(format!(
            "{kind} `{}`{user}; {rewrite}, or select an export that does not reach it",
            declaration.id
        ))
        .placed(declaration.span)
}
