//! Loop Calls v1: the user-function signatures a `while` or `for` body may
//! call.
//!
//! The source verifier, its recursive oracle, HIR resolution, and HIR
//! validation share these predicates so the four admission layers cannot
//! disagree. A loop body is its own per-iteration cleanup region, so a call
//! that consumes a body-local `string`, or returns a new `string`, settles
//! like any other owned call in that region: its staged arguments transfer
//! at the call's commit boundary and an unconsumed result is released when
//! the iteration ends. A consumed or returned `Vec<string>` settles the same way: its
//! elements and buffer are one owner in the region. Exact compiler-owned
//! Copy-scalar Vec parameters may be borrowed without transferring their
//! owner. Declared read-only input effects and output effects are allowed. A consumed outer
//! binding still changes ownership liveness inside the loop and keeps its
//! existing diagnostic. Calls of generic functions repeat only when nothing
//! owned crosses them.

use crate::ast::program_source::ProgramSource;
use crate::ast::{ParamMode, Type, TypeDeclarationKind};
use crate::hir::{OwnershipMode, ResolvedType};
use crate::source_verify::is_scalar_source_type;

/// Whether a traversal body assigns `source` at any depth. `for item in source`
/// reads one length snapshot and then the vector on every iteration, so a
/// mutable source is admitted only when nothing in the body replaces it. Names
/// are compared without scopes: a body-local shadow of `source` is refused too.
pub(crate) fn body_assigns(body: &crate::ast::Expr, source: &str) -> bool {
    let mut assigned = false;
    body.visit_all_nodes(&mut |expression| {
        if let crate::ast::ExprKind::Block { statements, .. } = &expression.kind {
            assigned |= statements.iter().any(|statement| {
                matches!(statement, crate::ast::Statement::Assign { name, .. } if name == source)
            });
        }
    });
    assigned
}

/// Loop-body parameters include Copy scalars, flat Copy variants and the flat Copy
/// records of `docs/COPY-RECORD-COLLECTIONS-V1.md`, alongside the admitted borrowed
/// views, collection carriers and consumed owners below. Each additive profile
/// keeps its own authenticated shape and ownership boundary.
pub(crate) fn ast_param_admitted(program: &dyn ProgramSource, mode: ParamMode, ty: &Type) -> bool {
    match mode {
        ParamMode::Value => {
            ast_copy_variant(program, ty)
                || ast_copy_record(program, ty)
                || is_scalar_source_type(ty)
                || *ty == Type::String
        }
        ParamMode::Own => {
            *ty == Type::String
                || ast_string_vec(ty)
                || crate::map_ops::ast_collection(ty)
                || crate::source_verify::owned_leaf_source_admitted(program, ty)
        }
        ParamMode::Borrow => {
            matches!(ty, Type::SliceU8 | Type::Str)
                || (matches!(ty, Type::Named { .. })
                    && crate::source_verify::owned_leaf_source_admitted(program, ty))
                || crate::map_ops::ast_collection(ty)
                || crate::vec_ops::ast_copy_vec(ty)
                || matches!(ty, Type::Named { name, arguments } if name == "Vec" && matches!(arguments.as_slice(), [element] if (crate::source_verify::copy_record_source_admitted(program, element) || crate::source_verify::owned_leaf_source_admitted(program, element))))
        }
        ParamMode::Shared => false,
    }
}

/// `Vec<string>`: one owner whose elements and buffer settle together.
fn ast_string_vec(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments }
        if name == "Vec" && arguments.as_slice() == [Type::String])
}

/// The resolved twin of [`ast_string_vec`].
pub(crate) fn resolved_string_vec(ty: &ResolvedType) -> bool {
    crate::vec_ops::resolved_vec_matches(ty, &ResolvedType::String)
}

/// The view subset reusable by whole-record owner renewal. Admission here
/// establishes only the carrier; ordinary ownership and loan replay must still
/// authenticate its named origin and reject overlap with the renewed owner.
pub(crate) fn ast_renewal_view(ty: &Type) -> bool {
    matches!(ty, Type::SliceU8 | Type::Str)
}

pub(crate) fn resolved_renewal_view(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::SliceU8 | ResolvedType::Str)
}

/// User loop calls may repeat only these already-declared authorities: reads,
/// and writes of the staged stdout and stderr. The capacity analysis still
/// refuses a repeated `stdout_write`/`stderr_write`, which cannot fail; only
/// the appends, whose runtime checks the whole invocation, may repeat.
/// The normal effect checker still requires the caller and module to grant
/// each effect; this predicate does not confer authority.
pub(crate) fn effects_admitted(effects: &[String]) -> bool {
    effects.iter().all(|effect| {
        matches!(
            effect.as_str(),
            crate::command_io_ops::ARGS_READ_EFFECT
                | crate::filesystem_ops::READ_EFFECT
                | crate::environment_ops::EFFECT
                | crate::clock_ops::EFFECT
                | crate::host_io_ops::STDOUT_WRITE_EFFECT
                | crate::command_io_ops::STDERR_WRITE_EFFECT
        )
    })
}

/// Loop-body results include Copy scalars, flat Copy variants, flat Copy records
/// (`docs/COPY-RECORD-COLLECTIONS-V1.md`), new `string` values, a new
/// `Vec<string>` and the independently authenticated owned-leaf/collection
/// profiles below.
pub(crate) fn ast_result_admitted(program: &dyn ProgramSource, ty: &Type) -> bool {
    is_scalar_source_type(ty)
        || *ty == Type::String
        || ast_copy_variant(program, ty)
        || ast_copy_record(program, ty)
        || crate::source_verify::owned_leaf_source_admitted(program, ty)
        || crate::map_ops::ast_collection(ty)
        || ast_string_vec(ty)
}

/// The resolved twin of [`ast_param_admitted`].
pub(crate) fn resolved_param_admitted(
    declarations: &crate::hir::DeclarationIndex,
    ownership: OwnershipMode,
    ty: &ResolvedType,
) -> bool {
    match ownership {
        OwnershipMode::Value => {
            crate::hir::is_scalar_resolved_type(ty)
                || *ty == ResolvedType::String
                || resolved_match_scrutinee_admitted(declarations, ty)
                || crate::hir::copy_record_collection::reassignable(declarations, ty)
        }
        OwnershipMode::Own => {
            *ty == ResolvedType::String
                || resolved_string_vec(ty)
                || crate::map_ops::is_collection(ty)
                || crate::hir::owned_leaf_collection::layout(declarations, ty).is_some()
        }
        OwnershipMode::Borrow => {
            matches!(ty, ResolvedType::SliceU8 | ResolvedType::Str)
                || (matches!(ty, ResolvedType::Nominal { .. })
                    && crate::hir::owned_leaf_collection::layout(declarations, ty).is_some())
                || crate::map_ops::is_collection(ty)
                || crate::vec_ops::resolved_copy_vec(ty)
                || crate::hir::owned_leaf_collection::is_copy_or_leaf_vec(declarations, ty)
        }
        OwnershipMode::Shared => false,
    }
}

/// The resolved twin of [`ast_result_admitted`].
pub(crate) fn resolved_result_admitted(
    declarations: &crate::hir::DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    crate::hir::is_scalar_resolved_type(ty)
        || *ty == ResolvedType::String
        || resolved_match_scrutinee_admitted(declarations, ty)
        || crate::hir::copy_record_collection::reassignable(declarations, ty)
        || crate::hir::owned_leaf_collection::copy_or_leaf_admitted(declarations, ty)
        || crate::map_ops::is_collection(ty)
        || resolved_string_vec(ty)
}

/// A call of a declared generic function repeats per iteration only when its
/// type arguments and its instantiated by-value parameters and result are all
/// Copy scalars. Nothing owned crosses the call, so the iteration needs no
/// cleanup edge for it. Abstract type arguments stay refused.
pub(crate) fn ast_generic_call_admitted(
    function: &crate::ast::Function,
    type_arguments: &[Type],
) -> bool {
    let value = |ty: &Type| {
        crate::source_verify::substitute_function_type(function, type_arguments, ty)
            .is_some_and(|ty| is_scalar_source_type(&ty))
    };
    !type_arguments.is_empty()
        && type_arguments.len() == function.type_parameters.len()
        && type_arguments.iter().all(is_scalar_source_type)
        && effects_admitted(&function.effects)
        && function
            .params
            .iter()
            .all(|param| param.mode == ParamMode::Value && value(&param.ty))
        && value(&function.return_type)
}

/// The resolved twin of [`ast_generic_call_admitted`], over the instance.
pub(crate) fn resolved_generic_call_admitted(
    instance: &crate::hir::ResolvedFunction,
    type_arguments: &[ResolvedType],
) -> bool {
    !type_arguments.is_empty()
        && type_arguments
            .iter()
            .all(crate::hir::is_scalar_resolved_type)
        && effects_admitted(&instance.effects)
        && instance.params.iter().all(|param| {
            param.ownership == OwnershipMode::Value
                && crate::hir::is_scalar_resolved_type(&param.ty)
        })
        && crate::hir::is_scalar_resolved_type(&instance.return_type)
}

/// Owned String Loops v2: a `match` in a loop body is cleanup-inert when its
/// scrutinee is a Copy scalar or a variant whose every payload is a Copy
/// scalar (payload-free cases, `Option<i64>`, `Result<i64, u8>`, ...). Its
/// arms may still yield a `string`, which joins like any branch result.
pub(crate) fn resolved_match_scrutinee_admitted(
    declarations: &crate::hir::DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    if crate::hir::is_scalar_resolved_type(ty) {
        return true;
    }
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    let Some(cases) = declarations.variant_cases(declaration) else {
        return false;
    };
    cases.iter().all(|case| {
        case.fields.iter().all(|field| match &field.ty {
            ResolvedType::TypeParameter { index, .. } => arguments
                .get(*index as usize)
                .is_some_and(crate::hir::is_scalar_resolved_type),
            other => {
                crate::hir::is_scalar_resolved_type(other)
                    || crate::hir::copy_record_collection::admitted(declarations, other)
            }
        })
    })
}

/// The `SPX-T252` refusal for a loop-body `match` over any other scrutinee.
pub(crate) fn match_scrutinee_refusal(ty: &str) -> String {
    format!(
        "a match in a loop body needs a Copy scalar or a variant with only Copy scalar payloads; this one matches `{ty}`, so match it before the loop"
    )
}

/// A record with at least one field whose every direct field is a Copy scalar
/// after type substitution. Width, type parameters and a missing `@id` do not
/// matter: a loop body only builds, copies and replaces the value. The source
/// twin of `hir::copy_record_collection::reassignable` for records.
pub(crate) fn ast_copy_record(program: &dyn ProgramSource, ty: &Type) -> bool {
    let Type::Named { name, arguments } = ty else {
        return false;
    };
    let types = program.types();
    let Some(declaration) = types.iter().find(|item| item.name == *name) else {
        return false;
    };
    let TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return false;
    };
    arguments.len() == declaration.type_parameters.len()
        && !fields.is_empty()
        && fields.iter().all(|field| {
            is_scalar_source_type(&field.ty)
                || matches!(&field.ty, Type::Named { name, arguments: nested } if nested.is_empty()
                    && declaration
                        .type_parameters
                        .iter()
                        .position(|parameter| parameter.name == *name)
                        .and_then(|index| arguments.get(index))
                        .is_some_and(is_scalar_source_type))
        })
}

/// Exact source twin of the flat concrete Copy-payload variant classifier.
/// Only direct scalar fields or direct concrete scalar type arguments qualify.
pub(crate) fn ast_copy_variant(program: &dyn ProgramSource, ty: &Type) -> bool {
    let Type::Named { name, arguments } = ty else {
        return false;
    };
    let Some(declaration) = program
        .types()
        .iter()
        .chain(crate::prelude::declarations_for_program(program))
        .find(|d| d.name == *name)
    else {
        return false;
    };
    let TypeDeclarationKind::Variant { cases } = &declaration.kind else {
        return false;
    };
    if arguments.len() != declaration.type_parameters.len() {
        return false;
    }
    cases.iter().all(|case| {
        case.fields.iter().all(|field| {
            if is_scalar_source_type(&field.ty)
                || crate::source_verify::copy_record_source_admitted(program, &field.ty)
            {
                return true;
            }
            let Type::Named {
                name,
                arguments: nested,
            } = &field.ty
            else {
                return false;
            };
            nested.is_empty()
                && declaration
                    .type_parameters
                    .iter()
                    .position(|parameter| parameter.name == *name)
                    .and_then(|index| arguments.get(index))
                    .is_some_and(is_scalar_source_type)
        })
    })
}

pub(crate) mod byte_writer;
