//! The declared parameters of a call: a function of this file, with the type
//! arguments the call spells, and a method of a class of this file.
//!
//! ```text
//! tag<i64>(w, 3)    of fn tag<T>(name: string, value: T)    tag<i64>(string_from_str(w), 3)
//! list.add(w)       of fn add(self: List, name: string)     list.add(string_from_str(w))
//! ```

use std::collections::BTreeMap;

use crate::ast::{Expr, ExprKind, ParamMode, Program, Type, TypeDeclarationKind};
use crate::map_ops::MapOp;

use super::{call, Pass};

/// The parameter types of the methods a class declares, without `self`.
struct Class {
    parent: Option<String>,
    methods: BTreeMap<String, Vec<Type>>,
}

/// The classes of the file that take no type parameters.
#[derive(Default)]
pub(super) struct Classes(BTreeMap<String, Class>);

pub(super) fn classes(program: &Program) -> Classes {
    let mut known = BTreeMap::new();
    for declaration in &program.types {
        let TypeDeclarationKind::Class { methods, .. } = &declaration.kind else {
            continue;
        };
        if !declaration.type_parameters.is_empty() {
            continue;
        }
        let parent = match &declaration.extends {
            Some(Type::Named { name, .. }) => Some(name.clone()),
            _ => None,
        };
        let methods = methods
            .iter()
            .filter(|method| method.type_parameters.is_empty())
            .map(|method| {
                let params = method.params.iter().skip(1);
                let types = params.map(|param| param.ty.clone()).collect();
                (method.name.clone(), types)
            })
            .collect();
        known.insert(declaration.name.clone(), Class { parent, methods });
    }
    Classes(known)
}

impl Classes {
    /// The nearest declaration of `method`, from `class` to its last ancestor.
    fn parameters(&self, class: &str, method: &str) -> Option<&[Type]> {
        let mut class = self.0.get(class)?;
        // A chain that is longer than the file has classes is a cycle.
        for _ in 0..self.0.len() {
            if let Some(types) = class.methods.get(method) {
                return Some(types);
            }
            class = self.0.get(class.parent.as_ref()?)?;
        }
        None
    }
}

/// `ty` with each type parameter replaced by its argument.
fn substituted(ty: &Type, parameters: &[String], arguments: &[Type]) -> Type {
    let Type::Named {
        name,
        arguments: inner,
    } = ty
    else {
        return ty.clone();
    };
    if inner.is_empty() {
        let position = parameters.iter().position(|parameter| parameter == name);
        if let Some(argument) = position.and_then(|at| arguments.get(at)) {
            return argument.clone();
        }
    }
    Type::Named {
        name: name.clone(),
        arguments: inner
            .iter()
            .map(|ty| substituted(ty, parameters, arguments))
            .collect(),
    }
}

/// The parameters of the compiler function `name` that take a `usize`, as
/// `arg_utf8(0)`, `byte_range(view, 0, 4)` and `vec_reserve_exact<i64>(v, 8)`.
pub(super) fn sizes(name: &str, types: &[Type]) -> Vec<Option<Type>> {
    /// More than any host operation takes.
    const PARAMETERS: usize = 16;
    let count = |sized: bool| sized.then_some(Type::Usize);
    if let Some(op) = crate::command_io_ops::by_name(name) {
        return (0..PARAMETERS)
            .map(|index| count(crate::command_io_ops::accepts_ast(op, index, &Type::Usize)))
            .collect();
    }
    let resolved = crate::byte_ops::by_name(name)
        .map(crate::byte_ops::ByteOp::param_types)
        .or_else(|| crate::str_ops::by_name(name).map(crate::str_ops::StrOp::param_types));
    if let Some(params) = resolved {
        return params
            .iter()
            .map(|ty| count(*ty == crate::hir::ResolvedType::Usize))
            .collect();
    }
    if let (Some(op), Some(element)) = (crate::vec_ops::by_name(name), types.first()) {
        let owned = matches!(element, Type::Bytes | Type::String);
        return crate::vec_ops::ast_params_with_owned_element(op, element, owned)
            .into_iter()
            .map(|param| count(param.ty == Type::Usize))
            .collect();
    }
    match crate::map_ops::by_name(name) {
        Some(MapOp::KeyAt | MapOp::ValueAt | MapOp::SetKeyAt) => vec![None, Some(Type::Usize)],
        Some(MapOp::SetNew) => vec![Some(Type::Usize)],
        _ => Vec::new(),
    }
}

impl Pass<'_> {
    /// The parameter types of the function `name` of this file in a call that
    /// spells its type arguments `types`.
    pub(super) fn parameters(&self, name: &str, types: &[Type]) -> Option<Vec<Option<Type>>> {
        if self.scope.get(name).is_some() {
            return None;
        }
        let known = self.functions.get(name)?.as_ref()?;
        if known.type_parameters.len() != types.len() {
            return None;
        }
        let params = known.params.iter();
        Some(
            params
                .map(|(_, ty)| Some(substituted(ty, &known.type_parameters, types)))
                .collect(),
        )
    }

    /// The types of the arguments that a call of a generic function of this file
    /// lends: by the type arguments that the call spells, or by the argument.
    pub(super) fn lent_generic(
        &self,
        name: &str,
        types: &[Type],
        args: &[Expr],
    ) -> Option<Vec<Option<Type>>> {
        if self.scope.get(name).is_some() {
            return None;
        }
        let known = self.functions.get(name)?.as_ref()?;
        if known.type_parameters.is_empty()
            || !types.is_empty() && types.len() != known.type_parameters.len()
        {
            return None;
        }
        let params = known.params.iter().zip(args);
        Some(
            params
                .map(|((mode, ty), argument)| {
                    if *mode != ParamMode::Borrow || !matches!(ty, Type::Named { .. }) {
                        None
                    } else if types.is_empty() {
                        self.certain(argument)
                            .filter(|given| matches!(given, Type::Named { .. }))
                    } else {
                        Some(substituted(ty, &known.type_parameters, types))
                    }
                })
                .collect(),
        )
    }

    /// The result of a `map_*` or `set_*` call, by the key and value types that
    /// the call spells.
    pub(super) fn map_result(op: MapOp, types: &[Type]) -> Option<Type> {
        match op {
            MapOp::Len | MapOp::SetLen => return Some(Type::Usize),
            MapOp::Has | MapOp::SetHas => return Some(Type::Bool),
            MapOp::SetNew | MapOp::SetInsert | MapOp::SetRemove | MapOp::SetKeyAt => return None,
            _ => {}
        }
        // Parsing spells the types of every other map that it knows, and a call
        // without them takes no other map (`docs/MAP-SYNTAX-V1.md`).
        let [key, value] = match types {
            [] => [Type::String, Type::I64],
            [key, value] => [key.clone(), value.clone()],
            _ => return None,
        };
        Some(match op {
            MapOp::GetOr | MapOp::ValueAt => value,
            MapOp::KeyAt => key,
            _ => Type::Named {
                name: "Map".to_owned(),
                arguments: vec![key, value],
            },
        })
    }

    /// The receiver and the arguments of a method call.
    pub(super) fn method_call(&mut self, value: &mut Expr) {
        let ExprKind::MethodCall {
            receiver,
            method,
            type_arguments,
            args,
            ..
        } = &mut value.kind
        else {
            return;
        };
        self.value(receiver, None);
        let params = match self.certain(receiver) {
            Some(Type::Named { name, arguments })
                if arguments.is_empty() && type_arguments.is_empty() =>
            {
                self.classes
                    .parameters(&name, method)
                    .map_or_else(Vec::new, <[Type]>::to_vec)
            }
            _ => Vec::new(),
        };
        for (index, argument) in args.iter_mut().enumerate() {
            let declared = params.get(index);
            self.value(argument, declared);
            if let Some(ty) = declared {
                self.lend_text(argument, ty);
            }
        }
    }

    /// A literal is already a view, and a named `string` or the `string` field
    /// of a named record lends one.
    pub(super) fn lend_text(&self, argument: &mut Expr, declared: &Type) {
        if *declared != Type::Str {
            return;
        }
        if let ExprKind::String(text) = &mut argument.kind {
            argument.kind = ExprKind::BorrowedUtf8Literal(std::mem::take(text));
        } else if matches!(argument.kind, ExprKind::Var(_))
            && self.certain(argument) == Some(Type::String)
            || self.scope.body && self.owned_field(argument)
        {
            *argument = call("string_as_str", super::take(argument));
        }
    }
}
