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
                || ast_scalar_function(ty)
        }
        ParamMode::Own => {
            *ty == Type::String
                || ast_text_variant(program, ty)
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
                || matches!(ty, Type::Named { name, arguments } if name == "Vec" && matches!(arguments.as_slice(), [element] if (crate::source_verify::copy_record_source_element(program, element) || crate::source_verify::owned_leaf_source_admitted(program, element))))
        }
        ParamMode::Shared => false,
    }
}

/// `fn(i64) -> i64` and its kind: a function value over Copy scalars. A named
/// function or a closure passed for it owns nothing, because a closure
/// captures only Copy scalars, so the iteration has nothing to release.
fn ast_scalar_function(ty: &Type) -> bool {
    matches!(ty, Type::Function { parameters, result }
        if parameters.iter().all(is_scalar_source_type) && is_scalar_source_type(result))
}

/// The resolved twin of [`ast_scalar_function`].
pub(crate) fn resolved_scalar_function(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Function { parameters, result }
        if parameters.iter().all(crate::hir::is_scalar_resolved_type)
            && crate::hir::is_scalar_resolved_type(result))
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
/// including bounded network receives, bounded network sends, and writes of the staged stdout and stderr. The capacity analysis still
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
                | crate::network_io_ops::NETWORK_READ_EFFECT
                | crate::network_io_ops::NETWORK_WRITE_EFFECT
        )
    })
}

/// A callee that may receive or send network chunks owns each one in its own
/// frame. Only a Copy result may leave it, so no chunk outlives the pass. It
/// can use a connection it is given, but not open, accept or close one.
fn transfers(effects: &[String]) -> bool {
    effects.iter().any(|effect| {
        effect == crate::network_io_ops::NETWORK_READ_EFFECT
            || effect == crate::network_io_ops::NETWORK_WRITE_EFFECT
    })
}

/// [`ast_result_admitted`], narrowed to Copy results for a transferring callee.
pub(crate) fn ast_call_result_admitted(
    program: &dyn ProgramSource,
    effects: &[String],
    ty: &Type,
) -> bool {
    if transfers(effects) {
        is_scalar_source_type(ty)
            || (matches!(ty, Type::Named { name, arguments }
            if arguments.is_empty() && program.types().iter().any(|decl|
                decl.name == *name && matches!(decl.kind, TypeDeclarationKind::Record { .. })))
                && ast_copy_record(program, ty))
    } else {
        ast_result_admitted(program, ty)
    }
}

/// The resolved twin of [`ast_call_result_admitted`].
pub(crate) fn resolved_call_result_admitted(
    declarations: &crate::hir::DeclarationIndex,
    effects: &[String],
    ty: &ResolvedType,
) -> bool {
    if transfers(effects) {
        crate::hir::is_scalar_resolved_type(ty)
            || crate::hir::copy_record_collection::flat_copy_record(declarations, ty)
    } else {
        resolved_result_admitted(declarations, ty)
    }
}

/// Loop-body results include Copy scalars, flat Copy variants, flat Copy records
/// (`docs/COPY-RECORD-COLLECTIONS-V1.md`), new `string` values, a new
/// `Vec<string>`, a new variant that owns a `string`, and the independently
/// authenticated owned-leaf/collection profiles below.
pub(crate) fn ast_result_admitted(program: &dyn ProgramSource, ty: &Type) -> bool {
    is_scalar_source_type(ty)
        || *ty == Type::String
        || ast_copy_variant(program, ty)
        || ast_text_variant(program, ty)
        || ast_copy_record(program, ty)
        || crate::source_verify::owned_leaf_source_admitted(program, ty)
        || crate::map_ops::ast_collection(ty)
        || ast_string_vec(ty)
}

/// A class whose every member, inherited ones included, is a Copy scalar. Its
/// chain is given nearest first.
fn ast_copy_class(chain: &[&crate::ast::TypeDeclaration]) -> bool {
    let mut members = 0usize;
    for class in chain {
        let TypeDeclarationKind::Class { fields, .. } = &class.kind else {
            return false;
        };
        if !class.type_parameters.is_empty()
            || !fields.iter().all(|field| is_scalar_source_type(&field.ty))
        {
            return false;
        }
        members += fields.len();
    }
    members != 0
}

/// Whether a loop body may call the class method `name`. A method is a function
/// whose first parameter is its receiver, so the call needs the signature that
/// a function call needs, and a receiver that is a Copy value: then the
/// iteration neither moves nor releases it, also when an inherited method takes
/// the receiver through a prefix upcast.
///
/// These checks run before receivers have types, so they refuse a name only
/// when no class that answers to it, by declaring or inheriting it, qualifies.
/// HIR validation knows the receiver's class and decides on the exact callee,
/// with the same diagnostic. A name that no class answers to is left to the
/// ordinary unknown-method diagnostic.
pub(crate) fn ast_method_call_admitted(program: &dyn ProgramSource, name: &str) -> bool {
    let types = program.types();
    let mut answers = types
        .iter()
        .filter(|class| matches!(class.kind, TypeDeclarationKind::Class { .. }))
        .filter_map(|class| {
            let mut chain = vec![class];
            while let Some(Type::Named { name, .. }) = chain[chain.len() - 1].extends.as_ref() {
                match types.iter().find(|parent| parent.name == *name) {
                    // Unknown parents and cycles have their own diagnostics.
                    Some(parent) if chain.len() <= types.len() => chain.push(parent),
                    _ => break,
                }
            }
            let method = chain.iter().find_map(|holder| match &holder.kind {
                TypeDeclarationKind::Class { methods, .. } => {
                    methods.iter().find(|method| method.name == name)
                }
                _ => None,
            })?;
            Some(ast_copy_class(&chain) && ast_method_admitted(program, method))
        })
        .peekable();
    answers.peek().is_none() || answers.any(|admitted| admitted)
}

/// The signature half of [`ast_method_call_admitted`].
fn ast_method_admitted(program: &dyn ProgramSource, method: &crate::ast::Function) -> bool {
    method.type_parameters.is_empty()
        && effects_admitted(&method.effects)
        && ast_call_result_admitted(program, &method.effects, &method.return_type)
        && method
            .params
            .iter()
            .skip(1)
            .all(|param| ast_param_admitted(program, param.mode, &param.ty))
}

/// The `SPX-T252` refusal for any other class method call in a loop body.
pub(crate) fn method_call_refusal(name: &str) -> String {
    format!(
        "method `{name}` is not admitted in loop bodies; use a class with only Copy scalar fields and scalar/text signatures whose effects only read arguments, files or the environment, or write stdout or stderr"
    )
}

/// [`method_call_refusal`] for a call whose receiver has the class `class`.
pub(crate) fn exact_method_call_refusal(
    declarations: &crate::hir::DeclarationIndex,
    method: &crate::hir::DeclarationId,
    class: &crate::hir::DeclarationId,
    span: crate::ast::Span,
) -> crate::diagnostic::Diagnostic {
    let name = |id: &crate::hir::DeclarationId| {
        declarations
            .declaration(id)
            .map_or_else(|| id.to_string(), |item| item.name.clone())
    };
    let mut refusal = crate::diagnostic::Diagnostic::io(
        "SPX-T252",
        format!(
            "{} (receiver class `{}`)",
            method_call_refusal(&name(method)),
            name(class)
        ),
    );
    refusal.span = Some(span);
    refusal
}

/// The resolved twin of [`ast_copy_class`]: the members of a class include the
/// inherited ones.
pub(crate) fn resolved_copy_class(
    declarations: &crate::hir::DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    arguments.is_empty()
        && declarations
            .declaration(declaration)
            .is_some_and(|item| item.kind == crate::hir::DeclarationKind::Class)
        && declarations
            .record_fields(declaration)
            .is_some_and(|fields| {
                !fields.is_empty()
                    && fields
                        .iter()
                        .all(|field| crate::hir::is_scalar_resolved_type(&field.ty))
            })
}

/// Whether `index` is the receiver of the class method `target` and is a Copy
/// value.
pub(crate) fn resolved_receiver_admitted(
    declarations: &crate::hir::DeclarationIndex,
    target: &crate::hir::ResolvedFunction,
    index: usize,
) -> bool {
    index == 0
        && target.params[0].ownership == OwnershipMode::Value
        && declarations
            .declaration(&target.id)
            .and_then(|method| method.owner.as_ref())
            .is_some_and(|owner| {
                matches!(&target.params[0].ty, ResolvedType::Nominal { declaration, .. }
                    if declaration == owner)
            })
        && resolved_copy_class(declarations, &target.params[0].ty)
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
                || resolved_scalar_function(ty)
        }
        OwnershipMode::Own => {
            *ty == ResolvedType::String
                || resolved_text_variant(declarations, ty)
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
        || resolved_text_variant(declarations, ty)
        || crate::hir::copy_record_collection::reassignable(declarations, ty)
        || crate::hir::owned_leaf_collection::copy_or_leaf_admitted(declarations, ty)
        || crate::map_ops::is_collection(ty)
        || resolved_string_vec(ty)
}

/// A call of a declared generic function repeats per iteration only when its
/// type arguments and its instantiated by-value parameters and result are all
/// Copy scalars and each other parameter borrows a vector of them. Nothing owned
/// crosses the call, so the iteration needs no cleanup edge for it. Type arguments
/// that name parameters of the caller have their own rule,
/// [`ast_forwarded_generic_call_admitted`].
pub(crate) fn ast_generic_call_admitted(
    function: &crate::ast::Function,
    type_arguments: &[Type],
) -> bool {
    let concrete =
        |ty: &Type| crate::source_verify::substitute_function_type(function, type_arguments, ty);
    let value = |ty: &Type| concrete(ty).is_some_and(|ty| is_scalar_source_type(&ty));
    let lent = |ty: &Type| concrete(ty).is_some_and(|ty| crate::vec_ops::ast_copy_vec(&ty));
    !type_arguments.is_empty()
        && type_arguments.len() == function.type_parameters.len()
        && type_arguments.iter().all(is_scalar_source_type)
        && effects_admitted(&function.effects)
        && function.params.iter().all(|param| match param.mode {
            ParamMode::Value => value(&param.ty),
            ParamMode::Borrow => lent(&param.ty),
            ParamMode::Own | ParamMode::Shared => false,
        })
        && value(&function.return_type)
}

/// Whether some type arguments make a call of `function` repeatable. A call that
/// omits them is scanned before its arguments have types; the type check infers
/// them and then applies [`ast_generic_call_admitted`]. All Copy scalars fit alike.
pub(crate) fn ast_omitted_generic_call_admitted(function: &crate::ast::Function) -> bool {
    let scalars = vec![Type::I64; function.type_parameters.len()];
    ast_generic_call_admitted(function, &scalars)
}

/// Whether a call that passes on type parameters of its caller, `same<T>(item)`, is
/// repeatable for some of them. The template is scanned before `T` has a type; the
/// source check of every instance and the replay of every proved substitution hold
/// the concrete call to [`ast_generic_call_admitted`] and its resolved twin.
pub(crate) fn ast_forwarded_generic_call_admitted(
    function: &crate::ast::Function,
    type_arguments: &[Type],
    parameters: &[crate::ast::TypeParameterDeclaration],
) -> bool {
    let scalars: Vec<Type> = type_arguments
        .iter()
        .map(|argument| match argument {
            Type::Named { name, arguments }
                if arguments.is_empty()
                    && parameters.iter().any(|parameter| parameter.name == *name) =>
            {
                Type::I64
            }
            _ => argument.clone(),
        })
        .collect();
    ast_generic_call_admitted(function, &scalars)
}

/// The resolved twin of [`ast_generic_call_admitted`], over the instantiated
/// parameters, result and effects of the callee.
pub(crate) fn resolved_generic_call_admitted(
    params: &[crate::hir::ResolvedParam],
    return_type: &ResolvedType,
    effects: &[String],
    type_arguments: &[ResolvedType],
) -> bool {
    !type_arguments.is_empty()
        && type_arguments
            .iter()
            .all(crate::hir::is_scalar_resolved_type)
        && effects_admitted(effects)
        && params.iter().all(|param| match param.ownership {
            OwnershipMode::Value => crate::hir::is_scalar_resolved_type(&param.ty),
            OwnershipMode::Borrow => crate::vec_ops::resolved_copy_vec(&param.ty),
            OwnershipMode::Own | OwnershipMode::Shared => false,
        })
        && crate::hir::is_scalar_resolved_type(return_type)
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
                    || crate::recursive_variants::refers(declarations, other)
            }
        })
    })
}

/// A variant whose every payload is a Copy scalar, a flat Copy record or a
/// `string`, with at least one `string`: `Result<i64, string>`,
/// `Option<string>` or a declared one. An iteration owns such a value like a
/// `string`: `match own` moves the payload of the active case into the arm,
/// which releases it, and the body region releases the active case of a value
/// that nothing consumed, also after a borrowing match. One predicate for the
/// production verifier, the oracle and the HIR validator; it is apart from the
/// Copy classifier above, which also selects lowerings in the engines. A value
/// of an outer binding that `match own` consumes still changes ownership
/// liveness and keeps that diagnostic. `Bytes` payloads allocate and stay out.
pub(crate) fn ast_text_variant(program: &dyn ProgramSource, ty: &Type) -> bool {
    let Type::Named { name, arguments } = ty else {
        return false;
    };
    let types = program.types();
    // A declared type of the same name is not the prelude's.
    if matches!(name.as_str(), "Option" | "Result") && !types.iter().any(|item| item.name == *name)
    {
        return crate::source_verify::text_outcome_admitted(name, arguments);
    }
    if !arguments.is_empty() {
        return false;
    }
    let Some(TypeDeclarationKind::Variant { cases }) = types
        .iter()
        .find(|item| item.name == *name && item.type_parameters.is_empty())
        .map(|item| &item.kind)
    else {
        return false;
    };
    let mut fields = cases.iter().flat_map(|case| &case.fields);
    fields.clone().any(|field| field.ty == Type::String)
        && fields.all(|field| {
            field.ty == Type::String
                || is_scalar_source_type(&field.ty)
                || crate::source_verify::copy_record_source_admitted(program, &field.ty)
        })
}

/// The resolved twin of [`ast_text_variant`].
pub(crate) fn resolved_text_variant(
    declarations: &crate::hir::DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    crate::hir::is_admitted_owned_string_variant(declarations, ty)
}

/// The `SPX-T252` refusal for a loop-body `match` over any other scrutinee.
pub(crate) fn match_scrutinee_refusal(ty: &str) -> String {
    format!(
        "a match in a loop body needs a Copy scalar, a variant with only Copy scalar payloads, or a variant of Copy scalars and `string` such as `Option<string>` or `Result<T, string>`; this one matches `{ty}`, so match it before the loop"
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
    if matches!(declaration.kind, TypeDeclarationKind::Class { .. }) {
        // A class of Copy scalars, inherited ones included, is such a value.
        let mut chain = vec![declaration];
        while let Some(Type::Named { name, .. }) = chain[chain.len() - 1].extends.as_ref() {
            match types.iter().find(|item| item.name == *name) {
                Some(parent) if chain.len() <= types.len() => chain.push(parent),
                _ => return false,
            }
        }
        return arguments.is_empty() && ast_copy_class(&chain);
    }
    let TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return false;
    };
    arguments.len() == declaration.type_parameters.len()
        && !fields.is_empty()
        && fields.iter().all(|field| {
            is_scalar_source_type(&field.ty)
                || ast_scalar_variant(program, &field.ty)
                || matches!(&field.ty, Type::Named { name, arguments: nested } if nested.is_empty()
                    && declaration
                        .type_parameters
                        .iter()
                        .position(|parameter| parameter.name == *name)
                        .and_then(|index| arguments.get(index))
                        .is_some_and(is_scalar_source_type))
        })
}

/// The source twin of `hir::copy_record_collection::scalar_variant`.
fn ast_scalar_variant(program: &dyn ProgramSource, ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments } if arguments.is_empty()
        && program.types().iter().any(|item| item.name == *name
            && item.type_parameters.is_empty()
            && matches!(&item.kind, TypeDeclarationKind::Variant { cases }
                if cases.iter().flat_map(|case| &case.fields)
                    .all(|field| is_scalar_source_type(&field.ty)
                        || crate::recursive_variants::ast_program_refers(program, &field.ty)))))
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
                || crate::recursive_variants::ast_program_refers(program, &field.ty)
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
mod method_names;
pub(crate) use method_names::undecided as methods_undecided;
