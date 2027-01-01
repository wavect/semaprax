//! Exact, authority-free callable identities for Function Value v1.
use super::{
    DeclarationId, FunctionExecutionId, OwnershipMode, ResolvedExpr, ResolvedExprKind,
    ResolvedFunction, ResolvedProgram, ResolvedType,
};
use crate::diagnostic::Diagnostic;
use std::collections::BTreeSet;

pub fn scalar(ty: &ResolvedType) -> bool {
    super::nodes::is_scalar_resolved_type(ty)
}
pub fn is_signature(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Function { parameters, result } if parameters.len() <= 8 && parameters.iter().all(scalar) && scalar(result))
}
/// Internal helpers may transport scalar callable values; this does not admit
/// those signatures at an imported or selected public boundary.
pub(crate) fn private_helper_signature(function: &ResolvedFunction) -> bool {
    let slot = |ty: &ResolvedType| {
        scalar(ty) || is_signature(ty) || ty.is_once_function() || ty.is_mut_function()
    };
    function.effects.is_empty()
        && function.params.len() <= 8
        && function.params.iter().all(|p| {
            slot(&p.ty)
                && p.ownership
                    == if p.ty.is_once_function() || p.ty.is_mut_function() {
                        OwnershipMode::Own
                    } else {
                        OwnershipMode::Value
                    }
        })
        && slot(&function.return_type)
        && (function.params.iter().any(|p| is_signature(&p.ty))
            || is_signature(&function.return_type)
            || function.return_type.is_once_function()
            || function.return_type.is_mut_function()
            || function
                .params
                .iter()
                .any(|p| p.ty.is_once_function() || p.ty.is_mut_function()))
}
fn eligible(function: &ResolvedFunction) -> bool {
    function.effects.is_empty()
        && function.params.len() <= 8
        && function
            .params
            .iter()
            .all(|p| p.ownership == OwnershipMode::Value && scalar(&p.ty))
        && scalar(&function.return_type)
}

fn matches_signature(function: &ResolvedFunction, ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Function { parameters, result }
        if eligible(function)
            && function.return_type == **result
            && function.params.iter().map(|p| &p.ty).eq(parameters))
}

pub fn signature(function: &ResolvedFunction) -> Option<ResolvedType> {
    eligible(function).then(|| ResolvedType::Function {
        parameters: function.params.iter().map(|p| p.ty.clone()).collect(),
        result: Box::new(function.return_type.clone()),
    })
}
/// Visit resolved expressions in the function and its contracts without recursion.
/// Closure creation visits its captures. The nested callable body is a separate scope.
pub fn walk<'a>(function: &'a ResolvedFunction, mut visit: impl FnMut(&'a ResolvedExpr)) {
    walk_with(function, &mut visit);
}

#[inline(never)]
fn walk_with<'a>(function: &'a ResolvedFunction, visit: &mut dyn FnMut(&'a ResolvedExpr)) {
    let mut pending = function
        .requires
        .iter()
        .chain(std::iter::once(&function.body))
        .chain(&function.ensures)
        .collect::<Vec<_>>();
    while let Some(expr) = pending.pop() {
        visit(expr);
        super::push_resolved_expression_children_in_authored_order(expr, &mut pending);
    }
}
mod paid_walk;
pub(crate) use paid_walk::walk as try_walk;
mod funded;
#[cfg(test)]
pub(crate) use funded::walk_funded;
pub(crate) use funded::walk_funded_paying;
pub fn target_universe(program: &ResolvedProgram) -> Vec<&ResolvedFunction> {
    let mut ids = BTreeSet::new();
    for f in program.functions.iter().chain(
        program
            .function_instances
            .iter()
            .map(|instance| &instance.function),
    ) {
        walk(f, |e| {
            if let ResolvedExprKind::FunctionReference { target } = &e.kind {
                ids.insert(target.clone());
            }
        });
    }
    let mut functions = program
        .functions
        .iter()
        .filter(|f| ids.contains(&f.id))
        .collect::<Vec<_>>();
    functions.sort_by(|a, b| a.id.cmp(&b.id));
    functions
}
pub fn compatible_targets<'a>(
    program: &'a ResolvedProgram,
    ty: &ResolvedType,
) -> Vec<&'a ResolvedFunction> {
    let mut targets = target_universe(program);
    targets.retain(|f| matches_signature(f, ty));
    targets
}

/// Capacity alternatives visit named declarations before creation sites.
/// Graph callers sort the combined spellings before serialization.
pub(crate) fn candidate_names<'a>(
    program: &'a ResolvedProgram,
    ty: &'a ResolvedType,
) -> impl Iterator<Item = std::borrow::Cow<'a, str>> {
    use std::borrow::Cow;
    compatible_targets(program, ty)
        .into_iter()
        .map(|f| Cow::Borrowed(f.id.as_str()))
        .chain(
            super::closure::inventory(program)
                .into_iter()
                .filter(move |site| site.ty == *ty)
                .map(|site| Cow::Owned(super::closure::identity_text(&site.id))),
        )
}

/// The targets one invocation can enter. A captured callable has exactly the
/// targets that reach its capture; any other operand has its whole signature.
pub(crate) fn invocation_candidates(
    program: &ResolvedProgram,
    callable: &ResolvedExpr,
) -> Result<Vec<String>, Diagnostic> {
    if let Some(root) = super::closure::composed::captured_root(program, callable) {
        return Ok(super::closure::composed::capture_targets(program)?
            .remove(root)
            .into_iter()
            .flatten()
            .map(|target| target.as_str().to_owned())
            .collect());
    }
    Ok(candidate_names(program, &callable.ty)
        .map(std::borrow::Cow::into_owned)
        .collect())
}

pub fn requires_function_values(program: &ResolvedProgram) -> bool {
    program
        .functions
        .iter()
        .chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        )
        .any(function_uses_value)
        || program.function_templates.iter().any(template_uses_value)
}
pub(crate) fn validate_reference(
    program: &ResolvedProgram,
    target: &DeclarationId,
    ty: &ResolvedType,
) -> Result<(), Diagnostic> {
    let target = program
        .functions
        .iter()
        .find(|f| f.id == *target)
        .ok_or_else(|| error("function reference does not name a local monomorphic declaration"))?;
    if !matches_signature(target, ty) {
        return Err(error(
            "function reference has an ineligible or mismatched signature",
        ));
    }
    Ok(())
}
pub(crate) fn validate_invocation(expression: &ResolvedExpr) -> Result<(), Diagnostic> {
    validate_invocation_scoped(expression, None)
}
pub(crate) fn validate_invocation_scoped(
    expression: &ResolvedExpr,
    owner: Option<(&DeclarationId, usize)>,
) -> Result<(), Diagnostic> {
    let ResolvedExprKind::Invoke { callable, args } = &expression.kind else {
        return Err(error("expected invocation"));
    };
    if callable.ty.is_mut_function() {
        return if callable.ownership == OwnershipMode::Own
            && matches!(args.as_slice(), [argument] if argument.ty == ResolvedType::I64 && argument.ownership == OwnershipMode::Value)
            && expression.ty == ResolvedType::I64
            && expression.ownership == OwnershipMode::Value
            && matches!(&callable.kind, ResolvedExprKind::Place(p) if p.projections.is_empty())
        {
            Ok(())
        } else {
            Err(error(
                "mutable invocation requires its direct unique receiver and one i64 argument",
            ))
        };
    }
    if callable.ty.is_once_function() {
        return if callable.ownership == OwnershipMode::Own
            && args.is_empty()
            && expression.ty == ResolvedType::I64
            && expression.ownership == OwnershipMode::Value
            && matches!(&callable.kind, ResolvedExprKind::Place(p) if p.projections.is_empty())
        {
            Ok(())
        } else {
            Err(error("affine invocation must consume its exact owner once"))
        };
    }
    let ResolvedType::Function { parameters, result } = &callable.ty else {
        return Err(error("invocation target is not a function value"));
    };
    if !matches!(&callable.kind,ResolvedExprKind::Place(place) if place.projections.is_empty())
        || !(is_signature(&callable.ty)
            || owner.is_some_and(|(owner, count)| {
                super::generic_collection::callback(&callable.ty, owner, count)
            }))
        || callable.ownership != OwnershipMode::Value
        || args.len() != parameters.len()
        || args
            .iter()
            .zip(parameters)
            .any(|(a, p)| a.ty != *p || a.ownership != OwnershipMode::Value)
        || expression.ty != **result
        || expression.ownership != OwnershipMode::Value
    {
        return Err(error("invocation signature, argument or result mismatch"));
    }
    Ok(())
}
pub(crate) fn error(message: &str) -> Diagnostic {
    Diagnostic::io("SPX-H006", message)
}

mod recursive;
pub(crate) mod resolve;

pub(crate) static INVOKE_ID: std::sync::LazyLock<DeclarationId> = std::sync::LazyLock::new(|| {
    DeclarationId::compiler(crate::hir::CompilerDeclaration::FunctionInvoke)
});
pub(crate) fn invocation_params(
    expression: &ResolvedExpr,
) -> Result<Vec<super::ResolvedParam>, Diagnostic> {
    validate_invocation(expression)?;
    let ResolvedExprKind::Invoke { callable, .. } = &expression.kind else {
        unreachable!()
    };
    let parameters: &[ResolvedType] = match &callable.ty {
        ResolvedType::Function { parameters, .. } => parameters,
        ResolvedType::MutFunctionI64 => &[ResolvedType::I64],
        _ => unreachable!(),
    };
    Ok(parameters
        .iter()
        .enumerate()
        .map(|(index, ty)| super::ResolvedParam {
            id: super::ValueId::intrinsic_parameter(INVOKE_ID.as_str(), index),
            name: format!("arg{index}"),
            ty: ty.clone(),
            ownership: OwnershipMode::Value,
            span: expression.span,
        })
        .collect())
}

/// One immutable program and its private bodies for a complete call graph.
/// Keep each creation signature with its body: captures are extra parameters
/// in the body ABI and must not participate in dispatch matching.
pub(crate) struct CallInventory<'a> {
    program: &'a ResolvedProgram,
    named: Vec<&'a ResolvedFunction>,
    closures: Vec<(&'a ResolvedType, ResolvedFunction)>,
    captured: super::closure::composed::CaptureTargets,
}

impl<'a> CallInventory<'a> {
    pub(crate) fn new(program: &'a ResolvedProgram) -> Result<Self, Diagnostic> {
        let named = target_universe(program);
        let sites = super::closure::inventory(program);
        if named.len() + sites.len() > 256 {
            return Err(error(
                "function value target universe exceeds 256 declarations",
            ));
        }
        let closures = sites
            .into_iter()
            .map(|site| Ok((&site.ty, super::closure::closure_function(program, site)?)))
            .collect::<Result<_, Diagnostic>>()?;
        Ok(Self {
            program,
            named,
            closures,
            captured: super::closure::composed::capture_targets(program)?,
        })
    }

    pub(crate) fn executions(
        &self,
    ) -> impl Iterator<Item = (FunctionExecutionId, &ResolvedFunction)> {
        self.program
            .functions
            .iter()
            .chain(self.closures.iter().map(|(_, body)| body))
            .map(|f| (FunctionExecutionId::Monomorphic(f.id.clone()), f))
            .chain(self.program.function_instances.iter().map(|instance| {
                (
                    FunctionExecutionId::Generic(instance.id.clone()),
                    &instance.function,
                )
            }))
    }

    pub(crate) fn dependencies(
        &self,
        function: &ResolvedFunction,
        include_direct: impl Fn(&FunctionExecutionId) -> bool,
    ) -> BTreeSet<FunctionExecutionId> {
        let mut targets = BTreeSet::new();
        walk(function, |expression| match &expression.kind {
            ResolvedExprKind::Call {
                callee, instance, ..
            } => {
                let target = instance.as_ref().map_or_else(
                    || FunctionExecutionId::Monomorphic(callee.clone()),
                    |id| FunctionExecutionId::Generic(id.clone()),
                );
                if include_direct(&target) {
                    targets.insert(target);
                }
            }
            ResolvedExprKind::Invoke { callable, .. } => {
                if let ResolvedExprKind::Place(place) = &callable.kind {
                    if let Some(captured) = self.captured.get(&place.root) {
                        targets.extend(
                            captured
                                .iter()
                                .cloned()
                                .map(FunctionExecutionId::Monomorphic),
                        );
                        return;
                    }
                }
                let named = self
                    .named
                    .iter()
                    .copied()
                    .filter(|f| matches_signature(f, &callable.ty));
                let closures = self
                    .closures
                    .iter()
                    .filter(|(ty, _)| **ty == callable.ty)
                    .map(|(_, body)| body);
                targets.extend(
                    named
                        .chain(closures)
                        .map(|f| FunctionExecutionId::Monomorphic(f.id.clone())),
                );
            }
            _ => {}
        });
        targets
    }
}

pub(crate) fn validate_program(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    let _scope = crate::program_scope::enter(program);
    super::closure::mutable::validate_uses(program)?;
    super::closure::borrowed::validate_uses(program)?;
    if !paid_walk::requires(program)? {
        return Ok(());
    }
    let inventory = CallInventory::new(program)?;
    let edges = inventory
        .executions()
        .map(|(execution, function)| (execution, inventory.dependencies(function, |_| true)))
        .collect::<std::collections::BTreeMap<_, _>>();
    // Ordinary recursion is bounded at run time. A cycle matters only where a
    // callable value can enter it or a member invokes one.
    let mut by_value = BTreeSet::new();
    let mut pending = inventory
        .named
        .iter()
        .copied()
        .chain(inventory.closures.iter().map(|(_, body)| body))
        .map(|function| FunctionExecutionId::Monomorphic(function.id.clone()))
        .collect::<Vec<_>>();
    while let Some(next) = pending.pop() {
        if let Some(children) = edges.get(&next) {
            if by_value.insert(next) {
                pending.extend(children.iter().cloned());
            }
        }
    }
    let checked = inventory
        .executions()
        .filter(|(execution, function)| {
            by_value.contains(execution) || function_uses_value(function)
        })
        .collect::<Vec<_>>();
    for (root, function) in &checked {
        let mut visited = BTreeSet::new();
        // A proved self call drops only its own edge. Every longer way back to
        // the function, also through a callback target, is still a cycle.
        let own_edge = edges[root].contains(root)
            && !by_value.contains(root)
            && matches!(root, FunctionExecutionId::Monomorphic(_))
            && recursive::admits(function);
        let mut pending = edges[root]
            .iter()
            .filter(|next| !own_edge || *next != root)
            .collect::<Vec<_>>();
        while let Some(next) = pending.pop() {
            if next == root {
                return Err(error(
                    "function value candidate dependencies contain a cycle",
                ));
            }
            if visited.insert(next) {
                if let Some(children) = edges.get(next) {
                    pending.extend(children);
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn function_uses_value(f: &ResolvedFunction) -> bool {
    let mut found = matches!(
        f.return_type,
        ResolvedType::Function { .. }
            | ResolvedType::OnceFunction
            | ResolvedType::OnceFunctionI64
            | ResolvedType::OnceFunctionI64Pair
            | ResolvedType::MutFunctionI64
    ) || f.params.iter().any(|p| {
        matches!(
            p.ty,
            ResolvedType::Function { .. }
                | ResolvedType::OnceFunction
                | ResolvedType::OnceFunctionI64
                | ResolvedType::OnceFunctionI64Pair
                | ResolvedType::MutFunctionI64
        )
    });
    walk(f, |e| {
        found |= matches!(
            e.kind,
            ResolvedExprKind::Closure { .. }
                | ResolvedExprKind::FunctionReference { .. }
                | ResolvedExprKind::Invoke { .. }
        )
    });
    found
}

#[cfg(test)]
mod tests;

pub(crate) fn template_uses_value(template: &super::ResolvedFunctionTemplate) -> bool {
    let mut pending = template
        .requires
        .iter()
        .chain(std::iter::once(&template.body))
        .chain(&template.ensures)
        .collect::<Vec<_>>();
    if matches!(template.return_type, ResolvedType::Function { .. })
        || template.params.iter().any(|p| {
            matches!(
                p.ty,
                ResolvedType::Function { .. }
                    | ResolvedType::OnceFunction
                    | ResolvedType::OnceFunctionI64
                    | ResolvedType::OnceFunctionI64Pair
                    | ResolvedType::MutFunctionI64
            )
        })
    {
        return true;
    }
    while let Some(expression) = pending.pop() {
        if matches!(
            expression.kind,
            ResolvedExprKind::Closure { .. }
                | ResolvedExprKind::FunctionReference { .. }
                | ResolvedExprKind::Invoke { .. }
        ) {
            return true;
        }
        super::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}

pub(crate) fn cleanup_call(
    expression: &ResolvedExpr,
) -> Result<
    (
        &'static DeclarationId,
        &[ResolvedExpr],
        Vec<super::ResolvedParam>,
    ),
    Diagnostic,
> {
    if let Some((callee, args)) = super::closure::once::call(expression) {
        return Ok((
            callee,
            args,
            super::closure::once::params(callee).expect("closed affine call"),
        ));
    }
    let ResolvedExprKind::Invoke { args, .. } = &expression.kind else {
        return Err(error("missing callable cleanup boundary"));
    };
    Ok((&INVOKE_ID, args, invocation_params(expression)?))
}

#[cfg(test)]
pub(crate) use funded::work::{walk_funded_paying_with_work, walk_funded_with_work};
