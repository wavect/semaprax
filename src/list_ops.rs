//! Exact compiler-owned immutable `List<i64>` constructor and destructor lane.
//! The source type is algebraic even though its physical carrier is opaque.

use crate::ast::program_source::ProgramSource;
use crate::ast::{Param, ParamMode, Span, Type};
use crate::hir::{
    CompilerDeclaration, DeclarationId, OwnershipMode, ResolvedParam, ResolvedType, ValueId,
};

pub(crate) const LIST_ID: &str = "core.list";
pub(crate) const STEP_ID: &str = "core.list-step";
pub(crate) const NIL_CASE_ID: &str = "core.list-step.nil";
pub(crate) const CONS_CASE_ID: &str = "core.list-step.cons";
pub(crate) const HEAD_ID: &str = "core.list-step.cons.head";
pub(crate) const TAIL_ID: &str = "core.list-step.cons.tail";
pub(crate) const NIL_ID: &str = "core.list.nil";
pub(crate) const CONS_ID: &str = "core.list.cons";
pub(crate) const UNCONS_ID: &str = "core.list.uncons";
/// Makes the node that a field of a recursive variant refers to. Only the
/// resolver writes this call; no source name selects it.
pub(crate) const NODE_ID: &str = "core.list.node";
/// Copies the `string` of a text field of such a variant into the node store.
/// Only the resolver writes this call; no source name selects it.
pub(crate) const TEXT_ID: &str = "core.list.text";

/// A list over its length limit, or without memory for a cell.
pub(crate) const STATUS_DOMAIN: &str = "semaprax.runtime.v1";
pub(crate) const LIMIT_CODE: u32 = 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ListOp {
    Nil,
    Cons,
    Uncons,
    /// `recursive_variants`: one type argument, which is also its result.
    Node,
    /// `recursive_variants`: reads a `string` and gives a `str` of the store.
    Text,
}

/// The operations that a program can name.
pub(crate) const ALL: [ListOp; 3] = [ListOp::Nil, ListOp::Cons, ListOp::Uncons];

impl ListOp {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Nil => "list_nil",
            Self::Cons => "list_cons",
            Self::Uncons => "list_uncons",
            Self::Node => "recursive variant node",
            Self::Text => "recursive variant text",
        }
    }

    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Nil => NIL_ID,
            Self::Cons => CONS_ID,
            Self::Uncons => UNCONS_ID,
            Self::Node => NODE_ID,
            Self::Text => TEXT_ID,
        }
    }

    pub(crate) const fn argument_count(self) -> usize {
        match self {
            Self::Nil => 0,
            Self::Cons => 2,
            Self::Uncons | Self::Node | Self::Text => 1,
        }
    }

    pub(crate) fn ast_params(self) -> Vec<Param> {
        let list = ast_list();
        let make = |name: &str, mode, ty| Param {
            name: name.into(),
            mode,
            ty,
            span: Span::default(),
        };
        match self {
            Self::Nil | Self::Node | Self::Text => vec![],
            Self::Cons => vec![
                make("head", ParamMode::Value, Type::I64),
                make("tail", ParamMode::Value, list),
            ],
            Self::Uncons => vec![make("list", ParamMode::Value, list)],
        }
    }

    pub(crate) fn resolved_params(self) -> Vec<ResolvedParam> {
        self.ast_params()
            .into_iter()
            .enumerate()
            .map(|(index, param)| ResolvedParam {
                id: ValueId::intrinsic_parameter(self.id(), index),
                name: param.name,
                ownership: OwnershipMode::Value,
                ty: if self == Self::Cons && index == 0 {
                    ResolvedType::I64
                } else {
                    resolved_list()
                },
                span: Span::default(),
            })
            .collect()
    }

    /// The parameters and the result of a call with these type arguments.
    pub(crate) fn resolved_signature(
        self,
        type_arguments: &[ResolvedType],
    ) -> Option<(Vec<ResolvedParam>, ResolvedType)> {
        match (self, type_arguments) {
            (Self::Node, [node]) => Some((
                vec![ResolvedParam {
                    id: ValueId::intrinsic_parameter(self.id(), 0),
                    name: "value".into(),
                    ownership: OwnershipMode::Value,
                    ty: node.clone(),
                    span: Span::default(),
                }],
                node.clone(),
            )),
            (Self::Text, []) => Some((
                vec![ResolvedParam {
                    id: ValueId::intrinsic_parameter(self.id(), 0),
                    name: "text".into(),
                    ownership: OwnershipMode::Borrow,
                    ty: ResolvedType::String,
                    span: Span::default(),
                }],
                ResolvedType::Str,
            )),
            (Self::Node, _) | (_, [_, ..]) => None,
            (_, []) => Some((self.resolved_params(), self.resolved_return_type())),
        }
    }

    pub(crate) fn ast_return_type(self) -> Type {
        if self == Self::Uncons {
            ast_step()
        } else {
            ast_list()
        }
    }

    pub(crate) fn resolved_return_type(self) -> ResolvedType {
        if self == Self::Uncons {
            resolved_step()
        } else {
            resolved_list()
        }
    }
}

pub(crate) fn by_name(name: &str) -> Option<ListOp> {
    ALL.into_iter().find(|op| op.name() == name)
}

pub(crate) fn by_id(id: &str) -> Option<ListOp> {
    if !id.starts_with("core.list.") {
        return None;
    }
    ALL.into_iter()
        .chain([ListOp::Node, ListOp::Text])
        .find(|op| op.id() == id)
}

pub(crate) fn ast_list() -> Type {
    Type::Named {
        name: "List".into(),
        arguments: vec![Type::I64],
    }
}

pub(crate) fn ast_step() -> Type {
    Type::Named {
        name: "ListStep".into(),
        arguments: vec![Type::I64],
    }
}

pub(crate) fn resolved_list() -> ResolvedType {
    ResolvedType::Nominal {
        declaration: DeclarationId::compiler(CompilerDeclaration::List),
        arguments: vec![ResolvedType::I64],
    }
}

pub(crate) fn resolved_step() -> ResolvedType {
    ResolvedType::Nominal {
        declaration: DeclarationId::compiler(CompilerDeclaration::ListStep),
        arguments: vec![ResolvedType::I64],
    }
}

pub(crate) fn is_list(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == LIST_ID
        && matches!(arguments.as_slice(), [ResolvedType::I64]))
}

pub(crate) fn is_step(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == STEP_ID
        && matches!(arguments.as_slice(), [ResolvedType::I64]))
}

pub(crate) fn step_shape(index: &crate::hir::DeclarationIndex, ty: &ResolvedType) -> bool {
    if !is_step(ty) {
        return false;
    }
    canonical_step_shape(index)
}

fn canonical_step_shape(index: &crate::hir::DeclarationIndex) -> bool {
    let owner = DeclarationId::compiler(CompilerDeclaration::ListStep);
    let Some(cases) = index.variant_cases(&owner) else {
        return false;
    };
    matches!(cases, [nil, cons]
        if nil.id.as_str() == NIL_CASE_ID && nil.name == "Nil" && nil.index == 0 && nil.fields.is_empty()
        && cons.id.as_str() == CONS_CASE_ID && cons.name == "Cons" && cons.index == 1
        && matches!(cons.fields.as_slice(), [head, tail]
            if head.id.as_str() == HEAD_ID && head.name == "head" && head.index == 0 && is_step_parameter(&head.ty)
            && tail.id.as_str() == TAIL_ID && tail.name == "tail" && tail.index == 1
            && is_list_of_step_parameter(&tail.ty)))
}

fn is_step_parameter(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::TypeParameter { owner, index: 0 }
        if owner.as_str() == STEP_ID)
}

fn is_list_of_step_parameter(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == LIST_ID
        && matches!(arguments.as_slice(), [argument] if is_step_parameter(argument)))
}

pub(crate) fn validate_declarations(
    program: &crate::hir::ResolvedProgram,
) -> Result<(), crate::diagnostic::Diagnostic> {
    use crate::hir::DeclarationKind;
    for (id, key) in [
        (LIST_ID, CompilerDeclaration::List),
        (STEP_ID, CompilerDeclaration::ListStep),
    ] {
        let key = DeclarationId::compiler(key);
        let Some(declaration) = program.declarations.declaration(&key) else {
            continue;
        };
        let valid = declaration.identity_origin == crate::hir::IdentityOrigin::CompilerOwned
            && program
                .declarations
                .type_parameters(&key)
                .is_some_and(|parameters| parameters.len() == 1)
            && if id == LIST_ID {
                declaration.kind == DeclarationKind::Record
                    && declaration.name == "List"
                    && program
                        .declarations
                        .record_fields(&key)
                        .is_some_and(|fields| fields.is_empty())
            } else {
                declaration.kind == DeclarationKind::Variant
                    && declaration.name == "ListStep"
                    && canonical_step_shape(&program.declarations)
            };
        if !valid {
            return Err(crate::diagnostic::Diagnostic::io(
                "SPX-H006",
                "immutable list prelude declaration is not canonical",
            ));
        }
    }
    Ok(())
}

pub(crate) fn is_step_tail_field(
    owner: &DeclarationId,
    case: &DeclarationId,
    field: &crate::hir::ResolvedFieldDeclaration,
) -> bool {
    owner.as_str() == STEP_ID
        && case.as_str() == CONS_CASE_ID
        && field.id.as_str() == TAIL_ID
        && field.index == 1
        && field.name == "tail"
        && field.ty
            == ResolvedType::Nominal {
                declaration: DeclarationId::compiler(CompilerDeclaration::List),
                arguments: vec![ResolvedType::TypeParameter {
                    owner: owner.clone(),
                    index: 0,
                }],
            }
}

pub(crate) fn ast_is_list(ty: &Type) -> bool {
    *ty == ast_list() || *ty == ast_step()
}

pub(crate) fn program_uses_list(program: &dyn ProgramSource) -> bool {
    fn type_uses(ty: &Type) -> bool {
        match ty {
            Type::Named { name, arguments } => {
                matches!(name.as_str(), "List" | "ListStep") || arguments.iter().any(type_uses)
            }
            Type::Function { parameters, result } => {
                parameters.iter().any(type_uses) || type_uses(result)
            }
            _ => false,
        }
    }
    fn function_uses(function: &crate::ast::Function) -> bool {
        type_uses(&function.return_type)
            || function.params.iter().any(|param| type_uses(&param.ty))
            || function
                .requires
                .iter()
                .chain(std::iter::once(&function.body))
                .chain(&function.ensures)
                .any(|expression| {
                    let mut found = false;
                    expression.visit_calls(&mut |name, _| found |= by_name(name).is_some());
                    found
                })
    }
    program.functions().profile_iter().any(function_uses)
        || program.types().iter().any(|declaration| {
            matches!(&declaration.kind, crate::ast::TypeDeclarationKind::Class { methods, .. }
                if methods.iter().any(function_uses))
        })
}

pub(crate) fn resolved_program_uses_list(program: &crate::hir::ResolvedProgram) -> bool {
    crate::program_scope::fact(program, crate::program_scope::Fact::List, || {
        fn type_uses(ty: &ResolvedType) -> bool {
            let mut pending = vec![ty];
            while let Some(ty) = pending.pop() {
                match ty {
                    ResolvedType::Nominal {
                        declaration,
                        arguments,
                    } => {
                        if matches!(declaration.as_str(), LIST_ID | STEP_ID) {
                            return true;
                        }
                        pending.extend(arguments);
                    }
                    ResolvedType::Function { parameters, result } => {
                        pending.push(result);
                        pending.extend(parameters);
                    }
                    _ => {}
                }
            }
            false
        }
        fn expression_uses(expression: &crate::hir::ResolvedExpr) -> bool {
            let mut pending = vec![expression];
            while let Some(expression) = pending.pop() {
                if type_uses(&expression.ty) {
                    return true;
                }
                match &expression.kind {
                    crate::hir::ResolvedExprKind::Call {
                        callee,
                        type_arguments,
                        ..
                    } if by_id(callee.as_str())
                        .is_some_and(|op| !matches!(op, ListOp::Node | ListOp::Text))
                        || type_arguments.iter().any(type_uses) =>
                    {
                        return true;
                    }
                    crate::hir::ResolvedExprKind::ConstructRecord { record, .. }
                        if record.as_str() == LIST_ID =>
                    {
                        return true;
                    }
                    crate::hir::ResolvedExprKind::ConstructVariant { variant, .. }
                        if variant.as_str() == STEP_ID =>
                    {
                        return true;
                    }
                    _ => {}
                }
                crate::hir::push_resolved_expression_children_in_authored_order(
                    expression,
                    &mut pending,
                );
            }
            false
        }
        fn function_uses(function: &crate::hir::ResolvedFunction) -> bool {
            type_uses(&function.return_type)
                || function.params.iter().any(|param| type_uses(&param.ty))
                || function
                    .requires
                    .iter()
                    .chain(std::iter::once(&function.body))
                    .chain(&function.ensures)
                    .any(expression_uses)
        }
        program
            .functions
            .iter()
            .chain(
                program
                    .function_instances
                    .iter()
                    .map(|instance| &instance.function),
            )
            .any(function_uses)
    })
}

#[cfg(test)]
pub(crate) mod original_constructor;

// Closed ABI census for the additional cfg(test) trailing-active preparation.
// No reservation or identity authority is introduced by this numeric constant.
impl ListOp {
    pub(crate) const ID_CALL_CONTROLS: usize = 2 * std::mem::size_of::<Self>() // by-value actual/formal
        + 2 * std::mem::size_of::<Self>() // match scrutinee/receiving sum
        + 2 * std::mem::size_of::<&'static str>(); // return/caller receiver
}
