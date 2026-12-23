//! Generic functions of another module.
//!
//! A module resolves alone, with a copy of each declaration that it imports.
//! An ordinary function is copied as a signature. A generic function has to be
//! instantiated by its caller, so it is copied with its body; the instances go
//! back to the module that declares the template. A copied body must mean the
//! same in both modules, thus it names nothing that either module declares.

use crate::ast::{Expr, ExprKind, Function, ModuleUse, ModuleUseKind, ParamMode, Program};
use crate::ast::{Statement, Type};

enum Name<'a> {
    Value(&'a str),
    Callee(&'a str),
}

/// Whether an import of this function copies its body and not its signature.
/// Every constructor and every forecast of an imported declaration asks this.
pub(super) fn carries_body(provider: &Program, function: &Function) -> bool {
    crate::vec_ops::source_wrapper(provider, function).is_some()
        || crate::box_ops::source_wrapper(provider, function).is_some()
        || portable(provider, function)
}

/// A generic function over scalars and its type parameters that calls only
/// operations of the language.
pub(super) fn portable(provider: &Program, function: &Function) -> bool {
    function.explicit_id
        && !function.type_parameters.is_empty()
        && function.effects.is_empty()
        && function.yields.is_none()
        && function.follows.is_none()
        && signature_is_portable(function)
        && every_name(function, &mut |name| match name {
            Name::Value(name) => {
                function.params.iter().any(|param| param.name == name)
                    || !declares_function(provider, name)
            }
            Name::Callee(name) => !declares_function(provider, name),
        })
}

/// Whether this caller may import the function with its body.
pub(super) fn admitted(caller: &Program, provider: &Program, function: &Function) -> bool {
    carries_body(provider, function)
        && !(portable(provider, function) && captured_by(caller, function))
}

/// A function of the caller that has the name of a called operation would
/// change the copied body.
fn captured_by(caller: &Program, function: &Function) -> bool {
    !every_name(function, &mut |name| match name {
        Name::Value(_) => true,
        Name::Callee(name) => !declares_function(caller, name),
    })
}

/// The portable function that this import names.
pub(super) fn imported<'a>(
    programs: &'a [Program],
    module_use: &ModuleUse,
) -> Option<&'a Function> {
    if module_use.kind != ModuleUseKind::Function {
        return None;
    }
    let provider = programs
        .iter()
        .find(|provider| provider.module == module_use.target_module)?;
    provider
        .functions
        .iter()
        .find(|function| function.stable_id == module_use.persistent_id)
        .filter(|function| portable(provider, function))
}

fn declares_function(program: &Program, name: &str) -> bool {
    program.functions.iter().any(|item| item.name == name)
        || program
            .module_uses
            .iter()
            .any(|item| item.kind == ModuleUseKind::Function && item.alias == name)
}

fn signature_is_portable(function: &Function) -> bool {
    type_is_portable(function, &function.return_type)
        && function
            .params
            .iter()
            .all(|param| param.mode == ParamMode::Value && type_is_portable(function, &param.ty))
}

fn type_is_portable(function: &Function, ty: &Type) -> bool {
    match ty {
        Type::I64
        | Type::I32
        | Type::Char
        | Type::U8
        | Type::Usize
        | Type::F32
        | Type::F64
        | Type::Bool => true,
        Type::Named { name, arguments } => {
            arguments.is_empty()
                && function
                    .type_parameters
                    .iter()
                    .any(|parameter| parameter.name == *name)
        }
        _ => false,
    }
}

/// `false` for an expression outside the portable forms, or for a name that the
/// caller of this walk refuses.
fn every_name(function: &Function, accept: &mut impl FnMut(Name<'_>) -> bool) -> bool {
    let mut pending: Vec<&Expr> = function
        .requires
        .iter()
        .chain(std::iter::once(&function.body))
        .chain(&function.ensures)
        .collect();
    while let Some(expression) = pending.pop() {
        match &expression.kind {
            ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Char(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_) => {}
            ExprKind::Var(name) => {
                if !accept(Name::Value(name)) {
                    return false;
                }
            }
            ExprKind::Call {
                name,
                type_arguments,
                args,
            } => {
                if !accept(Name::Callee(name))
                    || !type_arguments
                        .iter()
                        .all(|ty| type_is_portable(function, ty))
                {
                    return false;
                }
                pending.extend(args);
            }
            ExprKind::Unary { value, .. } => pending.push(value),
            ExprKind::Binary { left, right, .. } => pending.extend([&**left, &**right]),
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => pending.extend([&**condition, &**then_branch, &**else_branch]),
            ExprKind::Block { statements, tail } => {
                for statement in statements {
                    match statement {
                        Statement::Let {
                            declared, value, ..
                        } if declared
                            .as_ref()
                            .is_none_or(|ty| type_is_portable(function, ty)) =>
                        {
                            pending.push(value);
                        }
                        Statement::Assign {
                            field: None, value, ..
                        } => pending.push(value),
                        Statement::While {
                            condition, body, ..
                        } => pending.extend([&**condition, &**body]),
                        _ => return false,
                    }
                }
                pending.push(tail);
            }
            _ => return false,
        }
    }
    true
}
