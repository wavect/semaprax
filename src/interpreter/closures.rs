//! Immutable scalar snapshot closures for the reference interpreter.

use super::*;

pub(super) const CAPTURE_SLOTS: usize = 8;

/// The function of each closure expression. The evaluator holds it and every
/// closure value shares it, so what is known of a function by its address stays
/// true for the whole evaluation.
pub(super) type CheckedFunctions = BTreeMap<hir::ExpressionId, Arc<ResolvedFunction>>;

#[derive(Debug, PartialEq)]
pub(super) struct ClosureValue {
    pub(super) target: DeclarationId,
    pub(super) parameters: Vec<crate::hir::ResolvedBinding>,
    pub(super) captures: Vec<(ValueId, Value)>,
    pub(super) function: Arc<ResolvedFunction>,
    pub(super) result: ResolvedType,
    pub(super) mutable: Option<super::mutable_closure::MutableState>,
}

impl Evaluator<'_> {
    pub(super) fn make_closure(
        &mut self,
        expression: &ResolvedExpr,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        let ResolvedExprKind::Closure {
            parameters,
            captures,
            body: _,
        } = &expression.kind
        else {
            unreachable!()
        };
        if captures.len() > CAPTURE_SLOTS {
            return Err(Flow::Guard("closure capture bound"));
        }
        let mut values = Vec::with_capacity(captures.len());
        for capture in captures {
            let value = self.evaluate(&capture.value, environment, depth)?;
            values.push((
                capture.binding.id.clone(),
                if expression.ty.is_once_function() {
                    value
                } else {
                    self.clone_value(&value)?
                },
            ));
        }
        let result = match &expression.ty {
            ResolvedType::Function { result, .. } => *result.clone(),
            ResolvedType::OnceFunction
            | ResolvedType::OnceFunctionI64
            | ResolvedType::OnceFunctionI64Pair
            | ResolvedType::MutFunctionI64 => ResolvedType::I64,
            _ => return Err(Flow::Guard("closure type")),
        };
        let function = Arc::clone(
            self.closure_functions
                .get(&expression.id)
                .ok_or(Flow::Guard("closure product outside checked inventory"))?,
        );
        let target = function.id.clone();
        let mutable = if expression.ty.is_mut_function() {
            let Some((_, Value::Int(state))) = values.first() else {
                return Err(Flow::Guard("mutable capture is not i64"));
            };
            Some(super::mutable_closure::MutableState::new(*state))
        } else {
            None
        };
        let value = ClosureValue {
            target,
            parameters: parameters.clone(),
            captures: values,
            function,
            result,
            mutable,
        };
        Ok(if expression.ty.is_once_function() {
            Value::OnceClosure(Box::new(value))
        } else {
            Value::Closure(Arc::new(value))
        })
    }
}

/// Derive body products once from the already validated retained program.
pub(super) fn checked_functions(
    program: &hir::ResolvedProgram,
) -> Result<CheckedFunctions, Diagnostic> {
    hir::closure::inventory(program)
        .into_iter()
        .map(|expression| {
            hir::closure::closure_function(program, expression)
                .map(|function| (expression.id.clone(), Arc::new(function)))
        })
        .collect()
}
