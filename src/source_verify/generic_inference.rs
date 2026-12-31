//! Bounded argument-directed inference. This pass observes type facts only;
//! ordinary argument checking remains the sole source ownership authority.
use super::binding::Binding;
use super::declared_type::{
    generic_function_arguments_are_admitted, generic_function_arguments_are_forwarded,
    substitute_function_type,
};
use super::type_table::TypeTable;
use crate::ast::program_source::{FunctionRef, ProgramSource};
#[cfg(test)]
use crate::ast::Function;
use crate::ast::{BinaryOp, Expr, ExprKind, Statement, Type, UnaryOp};
use std::collections::HashMap;

const MAX_EVIDENCE_DEPTH: usize = 128;
const MAX_EVIDENCE_NODES: usize = 4096;

#[derive(Default)]
struct EvidenceBudget {
    nodes: usize,
}

impl EvidenceBudget {
    fn visit(&mut self) -> Option<()> {
        self.nodes = self.nodes.checked_add(1)?;
        (self.nodes <= MAX_EVIDENCE_NODES).then_some(())
    }
}

pub(super) fn arguments_for_call(
    program: &dyn ProgramSource,
    current: &FunctionRef<'_>,
    target: &FunctionRef<'_>,
    call: &Expr,
    bindings: &HashMap<String, Binding>,
    functions: &crate::source_verify::function_map::FunctionMap<'_>,
    types: &TypeTable<'_>,
) -> Option<Vec<Type>> {
    let ExprKind::Call { args, .. } = &call.kind else {
        return None;
    };
    let mut budget = EvidenceBudget::default();
    infer_arguments(
        program,
        current,
        target,
        args,
        bindings,
        functions,
        types,
        &mut budget,
        0,
        Some(call),
    )
}

#[cfg(test)]
#[allow(dead_code)]
pub(super) fn arguments_ref(
    program: &dyn ProgramSource,
    current: &FunctionRef<'_>,
    target: &FunctionRef<'_>,
    args: &[Expr],
    bindings: &HashMap<String, Binding>,
    functions: &crate::source_verify::function_map::FunctionMap<'_>,
    types: &TypeTable<'_>,
) -> Option<Vec<Type>> {
    let mut budget = EvidenceBudget::default();
    infer_arguments(
        program,
        current,
        target,
        args,
        bindings,
        functions,
        types,
        &mut budget,
        0,
        None,
    )
}

/// One bounded static type fact for the template-forwarding precheck. This
/// observes the same expression forms as call inference and never checks or
/// evaluates the expression.
pub(super) fn expression_type_ref(
    program: &dyn ProgramSource,
    current: &FunctionRef<'_>,
    expression: &Expr,
    bindings: &HashMap<String, Binding>,
    functions: &crate::source_verify::function_map::FunctionMap<'_>,
    types: &TypeTable<'_>,
) -> Option<Type> {
    evidence(
        program,
        current,
        expression,
        bindings,
        functions,
        types,
        &mut EvidenceBudget::default(),
        0,
    )
}

/// Keeps one call's immutable declaration context and mutable evidence budget
/// together so recursive omitted calls cannot reset either bound.
#[allow(clippy::too_many_arguments)]
fn infer_arguments(
    program: &dyn ProgramSource,
    current: &FunctionRef<'_>,
    target: &FunctionRef<'_>,
    args: &[Expr],
    bindings: &HashMap<String, Binding>,
    functions: &crate::source_verify::function_map::FunctionMap<'_>,
    types: &TypeTable<'_>,
    budget: &mut EvidenceBudget,
    depth: usize,
    call: Option<&Expr>,
) -> Option<Vec<Type>> {
    if target.payload().type_parameters.is_empty() || args.len() != target.payload().params.len() {
        return None;
    }
    let parameters = target
        .payload()
        .type_parameters
        .iter()
        .enumerate()
        .map(|(index, parameter)| (parameter.name.as_str(), index))
        .collect::<HashMap<_, _>>();
    let mut inferred = vec![None; target.payload().type_parameters.len()];
    let unify = |formal: &Type, actual: &Type, inferred: &mut [Option<Type>]| {
        let mut pending = vec![(formal, actual)];
        while let Some((formal, actual)) = pending.pop() {
            if let Type::Named { name, arguments } = formal {
                if arguments.is_empty() {
                    if let Some(index) = parameters.get(name.as_str()) {
                        if inferred[*index].as_ref().is_some_and(|old| old != actual) {
                            return None;
                        }
                        inferred[*index] = Some(actual.clone());
                        continue;
                    }
                }
            }
            if let (
                Type::Named {
                    name: a,
                    arguments: aa,
                },
                Type::Named {
                    name: b,
                    arguments: ba,
                },
            ) = (formal, actual)
            {
                if a != b || aa.len() != ba.len() {
                    return None;
                }
                pending.extend(aa.iter().zip(ba));
            } else if let (
                Type::Function {
                    parameters: a,
                    result: ar,
                },
                Type::Function {
                    parameters: b,
                    result: br,
                },
            ) = (formal, actual)
            {
                if a.len() != b.len() {
                    return None;
                }
                pending.extend(a.iter().zip(b));
                pending.push((ar, br));
            } else if formal != actual {
                return None;
            }
        }
        Some(())
    };
    for (formal, expression) in target.payload().params.iter().zip(args) {
        let actual = evidence(
            program, current, expression, bindings, functions, types, budget, depth,
        )?;
        unify(&formal.ty, &actual, &mut inferred)?;
    }
    if inferred.iter().any(Option::is_none) {
        let expected = current.expected_result(call?)?;
        unify(&target.payload().return_type, expected, &mut inferred)?;
    }
    inferred.into_iter().collect()
}

/// The result of an operation of the language, where the call alone decides it: a
/// length, a typed vector allocation or push, a typed element read, or a scalar.
pub(crate) fn operation_result(name: &str, type_arguments: &[Type], arity: usize) -> Option<Type> {
    use crate::vec_ops::VecOp;
    if let (Some(op @ (VecOp::Len | VecOp::Get | VecOp::WithCapacity | VecOp::Push)), [element]) =
        (crate::vec_ops::by_name(name), type_arguments)
    {
        return (arity == op.arity()).then(|| op.ast_return_type(element));
    }
    if !type_arguments.is_empty() {
        return None;
    }
    crate::string_ops::by_call(name, arity)
        .map(crate::string_ops::StringOp::ast_return_type)
        .filter(crate::source_verify::is_scalar_source_type)
}

/// Binds the names of a traversal for the forwarding precheck. The row of a vector
/// of scalars or of a type parameter has the element type, a position is `usize`;
/// every other row gives no evidence and hides the outer name.
pub(super) fn bind_row(
    program: &dyn ProgramSource,
    current: &FunctionRef<'_>,
    statement: &Statement,
    scope: &mut HashMap<String, Binding>,
    functions: &crate::source_verify::function_map::FunctionMap<'_>,
    types: &TypeTable<'_>,
    binding: fn(Type) -> Binding,
) {
    let (Statement::For { item, values, .. }
    | Statement::ForBorrow { item, values, .. }
    | Statement::ForOwn { item, values, .. }) = statement
    else {
        return;
    };
    let parameters = &current.payload().type_parameters;
    let row = match expression_type_ref(program, current, values, scope, functions, types) {
        Some(Type::Named { name, arguments }) if name == "Vec" => arguments.into_iter().next(),
        _ => None,
    }
    .filter(|row| {
        crate::source_verify::is_scalar_source_type(row)
            || matches!(row, Type::Named { name, arguments } if arguments.is_empty()
                && parameters.iter().any(|parameter| parameter.name == *name))
    });
    scope.remove(item);
    if let Some(row) = row {
        scope.insert(item.clone(), binding(row));
    }
    if let Statement::ForBorrow {
        index: Some(index), ..
    } = statement
    {
        scope.insert(index.name.clone(), binding(Type::Usize));
    }
}

fn numeric(ty: &Type) -> bool {
    matches!(
        ty,
        Type::I64 | Type::I32 | Type::U8 | Type::Usize | Type::F32 | Type::F64
    )
}

fn ordered(ty: &Type) -> bool {
    matches!(
        ty,
        Type::I64
            | Type::I32
            | Type::U32
            | Type::Char
            | Type::U8
            | Type::Usize
            | Type::F32
            | Type::F64
            | Type::String
            | Type::Str
    )
}

/// Pure structural evidence shares the enclosing call's budget and does not
/// enter the ordinary expression verifier.
#[allow(clippy::too_many_arguments)]
fn evidence(
    program: &dyn ProgramSource,
    current: &FunctionRef<'_>,
    expression: &Expr,
    bindings: &HashMap<String, Binding>,
    functions: &crate::source_verify::function_map::FunctionMap<'_>,
    types: &TypeTable<'_>,
    budget: &mut EvidenceBudget,
    depth: usize,
) -> Option<Type> {
    if depth >= MAX_EVIDENCE_DEPTH || budget.visit().is_none() {
        return None;
    }
    let next = depth.checked_add(1)?;
    Some(match &expression.kind {
        ExprKind::Int(_) => Type::I64,
        ExprKind::Int32(_) => Type::I32,
        ExprKind::Uint32(_) => Type::U32,
        ExprKind::Uint8(_) => Type::U8,
        ExprKind::Usize(_) => Type::Usize,
        ExprKind::Char(_) => Type::Char,
        ExprKind::Float32(_) => Type::F32,
        ExprKind::Float64(_) => Type::F64,
        ExprKind::Bool(_) => Type::Bool,
        ExprKind::String(_) => Type::String,
        // The parser preserves explicit vec_of<T> as a checked expansion
        // marker. Its element type supplies evidence, not ownership or item
        // validity; ordinary checking still visits the complete expansion.
        ExprKind::VecConstructor { count, .. } => {
            let steps = usize::try_from(*count).ok()?.checked_add(1)?;
            budget.nodes = budget.nodes.checked_add(steps)?;
            if budget.nodes > MAX_EVIDENCE_NODES {
                return None;
            }
            crate::ast::vec_constructor::return_type(expression)?
        }
        ExprKind::Var(name) => match bindings.get(name) {
            Some(binding) => binding.ty.clone(),
            None => super::declared_type::function_value_signature(functions.get(name)?.payload())?,
        },
        // A field of a named value. A row of a traversal lends its fields under
        // other types and gives no evidence.
        ExprKind::Project { base, field, .. }
            if matches!(base.kind, ExprKind::Var(_) | ExprKind::Project { .. })
                && super::record_traversal::project(expression, bindings, types).is_none() =>
        {
            let owner = evidence(
                program, current, base, bindings, functions, types, budget, next,
            )?;
            let Type::Named { name, .. } = &owner else {
                return None;
            };
            types.record_field_type(&owner, types.declared_field(name, field)?)?
        }
        ExprKind::ConstructRecord {
            type_name,
            type_arguments,
            ..
        }
        | ExprKind::ConstructVariant {
            type_name,
            type_arguments,
            ..
        } => Type::Named {
            name: type_name.clone(),
            arguments: type_arguments.clone(),
        },
        ExprKind::Unary { op, value } => {
            let value = evidence(
                program, current, value, bindings, functions, types, budget, next,
            )?;
            match op {
                UnaryOp::Neg if matches!(value, Type::I64 | Type::I32 | Type::F32 | Type::F64) => {
                    value
                }
                UnaryOp::Not if value == Type::Bool => Type::Bool,
                UnaryOp::Neg | UnaryOp::Not => return None,
            }
        }
        ExprKind::Binary { op, left, right } => {
            let left = evidence(
                program, current, left, bindings, functions, types, budget, next,
            )?;
            let right = evidence(
                program, current, right, bindings, functions, types, budget, next,
            )?;
            if left != right {
                return None;
            }
            match op {
                BinaryOp::Add if left == Type::U32 => Type::U32,
                BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div if numeric(&left) => {
                    left
                }
                BinaryOp::Rem if matches!(left, Type::I64 | Type::I32 | Type::U8 | Type::Usize) => {
                    left
                }
                BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge if ordered(&left) => {
                    Type::Bool
                }
                BinaryOp::Eq | BinaryOp::Ne => Type::Bool,
                BinaryOp::And | BinaryOp::Or if left == Type::Bool => Type::Bool,
                _ => return None,
            }
        }
        ExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            if evidence(
                program, current, condition, bindings, functions, types, budget, next,
            )? != Type::Bool
            {
                return None;
            }
            let then_branch = evidence(
                program,
                current,
                then_branch,
                bindings,
                functions,
                types,
                budget,
                next,
            )?;
            let else_branch = evidence(
                program,
                current,
                else_branch,
                bindings,
                functions,
                types,
                budget,
                next,
            )?;
            if then_branch != else_branch {
                return None;
            }
            then_branch
        }
        ExprKind::Block { statements, tail } if statements.is_empty() => evidence(
            program, current, tail, bindings, functions, types, budget, next,
        )?,
        ExprKind::Call {
            name,
            type_arguments,
            args,
        } => {
            let Some(target) = functions.get(name.as_str()) else {
                return operation_result(name, type_arguments, args.len());
            };
            if args.len() != target.payload().params.len() {
                return None;
            }
            let arguments = if target.payload().type_parameters.is_empty() {
                if !type_arguments.is_empty() {
                    return None;
                }
                return Some(target.payload().return_type.clone());
            } else if type_arguments.is_empty() {
                infer_arguments(
                    program, current, target, args, bindings, functions, types, budget, next, None,
                )?
            } else if type_arguments.len() != target.payload().type_parameters.len() {
                return None;
            } else {
                type_arguments.clone()
            };
            if !generic_arguments_are_admitted(program, current, target, &arguments, types) {
                return None;
            }
            substitute_function_type(target.payload(), &arguments, &target.payload().return_type)?
        }
        _ => return None,
    })
}

fn generic_arguments_are_admitted(
    program: &dyn ProgramSource,
    current: &FunctionRef<'_>,
    target: &FunctionRef<'_>,
    arguments: &[Type],
    types: &TypeTable<'_>,
) -> bool {
    generic_function_arguments_are_admitted(target.payload(), arguments, types)
        || generic_function_arguments_are_forwarded(current.payload(), target.payload(), arguments)
        || crate::vec_ops::source_arguments_are_admitted_ref(program, target, arguments)
        || crate::box_ops::source_arguments_are_admitted_ref(program, target, arguments)
}

#[cfg(test)]
#[allow(
    dead_code,
    reason = "Retained compatibility entry for independently compiled historical and semantic controls."
)]
pub(super) fn expression_type(
    program: &dyn ProgramSource,
    current: &Function,
    expression: &Expr,
    bindings: &HashMap<String, Binding>,
    functions: &crate::source_verify::function_map::FunctionMap<'_>,
    types: &TypeTable<'_>,
) -> Option<Type> {
    expression_type_ref(
        program,
        &FunctionRef::ordinary(current),
        expression,
        bindings,
        functions,
        types,
    )
}
