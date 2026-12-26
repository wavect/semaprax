//! Program-level AST lowering.
//!
//! Entry point resolution, record layout validation, function and
//! function-template lowering, instance discovery, and type lowering.

use crate::ast::program_source::FunctionRef;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::ast::{
    ImportFailure, ParamMode, ResourceLifecycleKind, Span, Type, TypeDeclarationKind,
};
use crate::bounded_output::{reservation_stage_guard, staged, ReservationStage};
use crate::cleanup::CleanupInventory;
use crate::cleanup_plan::CleanupPlan;
use crate::diagnostic::Diagnostic;
use crate::loan_plan::LoanPlan;

use self::agent_identity::AgentIdentityFailure;
use super::byte_slice_provenance::derive_byte_slice_provenance;
use super::hir_error;
use super::ids::{DeclarationId, FunctionExecutionId, FunctionInstanceId, ValueId};
use super::monomorphize::materialize_function_template;
use super::nodes::{
    admitted_owned_byte_prelude_instance, DeclarationKind, OwnershipMode, ResolvedFunction,
    ResolvedFunctionInstance, ResolvedFunctionTemplate, ResolvedImport, ResolvedImportFailure,
    ResolvedImportParameter, ResolvedImportResult, ResolvedImportResultKind, ResolvedInterface,
    ResolvedParam, ResolvedProgram, ResolvedResourceDrop, ResolvedResourceDropKind, ResolvedType,
    ResolvedTypeDeclaration, ResolvedTypeDeclarationKind, ResolvedTypeParameterDeclaration,
};
use super::{validate, Binding, Resolver};

/// The refusals of loop admission that checked source can reach: each names a
/// limit of loop bodies, which the source verifier refuses with `SPX-T252` where
/// it sees it. Every other `SPX-H006` is a defect of the resolved program.
const LOOP_LIMITS: [&str; 10] = [
    LOOP_PLACE_LIMIT,
    "loop string_from_str requires",
    "loop text reads require",
    "while loop byte range lacks",
    "while loop byte ranges require",
    "while loop indexed byte read lacks",
    "while loop indexed byte reads require",
    "while loops cannot construct byte views",
    "while loops cannot contain fixed-array literals",
    "while loops cannot contain generic calls",
];
const LOOP_PLACE_LIMIT: &str = "while loop places must be Copy scalars";

fn loop_refusal(mut refusal: Diagnostic) -> Diagnostic {
    if refusal.code != "SPX-H006"
        || !LOOP_LIMITS
            .iter()
            .any(|limit| refusal.message.starts_with(limit))
    {
        return refusal;
    }
    refusal.code = "SPX-T252";
    if refusal.message.starts_with(LOOP_PLACE_LIMIT) {
        refusal.message = "a loop body cannot use a whole value of this type, such as a list of records that hold texts".into();
    }
    if refusal.help.is_none() {
        refusal.help = Some("move this step into a function that takes and returns scalars or texts, and call it in the loop".into());
    }
    refusal
}

/// A placed internal refusal also names the file, like any source diagnostic.
fn refused_in(program: &dyn super::ProgramSource, refusal: Diagnostic) -> Diagnostic {
    let refusal = loop_refusal(refusal);
    // `SPX-T252` here is validation's refusal of one exact method call in a loop,
    // `SPX-T218` the cleanup plan's refusal of a `?` beside a live owned value.
    if matches!(refusal.code, "SPX-H006" | "SPX-T218" | "SPX-T252")
        && refusal.span.is_some()
        && refusal.path.is_none()
    {
        refusal.at_path(program.path())
    } else {
        refusal
    }
}

/// The refusals of a template that source can reach: each names a construct that
/// the generic profile leaves out. Every other `SPX-H006` is a defect of the
/// resolved program and keeps its code.
const TEMPLATE_LIMITS: [&str; 8] = [
    "a value of type `",
    "a field of a record cannot be assigned inside a generic function",
    "generic record match must have one complete unguarded arm",
    "generic template uses portable byte data outside the generic slice",
    "generic templates cannot call generic function instances",
    "generic templates cannot construct literal formats",
    "generic templates do not admit lexical discard statements",
    "iterator elements must be concrete Copy scalars",
];
/// How the refusal of an element type by a vector or box operation ends.
const ELEMENT_LIMIT: &str = "` has an inadmissible element type";

/// A generic body passed every source check, but the closed set of shapes that a
/// template admits is decided here. A shape outside it is a limit of the
/// language, not a defect, so the refusal names the statement and a rewrite.
fn template_refusal(program: &dyn super::ProgramSource, refusal: Diagnostic) -> Diagnostic {
    let owner = refusal.span.and_then(|at| {
        program.functions().iter().find(|function| {
            let body = function.payload().body.span;
            !function.payload().type_parameters.is_empty()
                && body.start <= at.start
                && at.end <= body.end
        })
    });
    let limit = matches!(refusal.code, "SPX-H006" | "SPX-T290")
        && (refusal.message.ends_with(ELEMENT_LIMIT)
            || TEMPLATE_LIMITS
                .iter()
                .any(|limit| refusal.message.starts_with(limit)));
    let Some(function) = owner.filter(|_| limit) else {
        return refused_in(program, refusal);
    };
    Diagnostic {
        code: "SPX-T226",
        message: format!(
            "generic function `{}` cannot use this statement: {}",
            function.payload().name,
            refusal.message
        )
        .into(),
        ..refused_in(program, refusal)
    }
    .with_help("move the statement into a function without type parameters and call that function")
}

/// Cleanup replay names its function instead of carrying a position. Its fixed
/// work limits, which only a very large function or program reaches, are size
/// limits of the source like its nesting depth, not defects of the plan, so
/// they carry the same code.
fn placed_refusal(
    program: &dyn super::ProgramSource,
    resolved: &ResolvedProgram,
    mut refusal: Diagnostic,
) -> Diagnostic {
    let is = |limits: &[&str]| limits.iter().any(|limit| refusal.message.contains(limit));
    // These name no function; the longest body needs the most of them.
    let census = is(&[
        "census exceeds admitted scratch",
        "finalizer census exceeds",
    ]);
    let whole = census || is(&["program-wide cleanup work budget exhausted"]);
    let one = is(&["cleanup replay work budget exhausted", "the global budget"]);
    let named = if census {
        crate::cleanup_plan::work_limit::largest(resolved)
    } else {
        let instances = resolved.function_instances.iter().map(|i| &i.function);
        resolved.functions.iter().chain(instances).find(|function| {
            refusal
                .message
                .contains(&format!("function `{}`", function.id))
        })
    };
    let Some(function) = named else {
        return template_refusal(program, refusal);
    };
    if census {
        // Construction places it at the function it had reached.
        refusal.span = Some(function.body.span);
    }
    let refusal = refused_in(program, refusal.refused_at(function.body.span));
    let (message, help) = if whole {
        (
            format!(
                "the program exceeds the admitted cleanup work; function `{}` needs the most of it",
                function.id
            ),
            "move part of its body into a helper function, or use a generic function with fewer types",
        )
    } else if one {
        (
            format!(
                "function `{}` exceeds the admitted cleanup work: too many branches and owned values to check at once",
                function.id
            ),
            "move part of its body into a helper function",
        )
    } else {
        return template_refusal(program, refusal);
    };
    Diagnostic {
        code: "SPX-P207",
        message: message.into(),
        ..refusal
    }
    .with_help(help)
}

include!("resolve_program_methods.rs");
include!("resolve_type_methods.rs");

#[cfg(test)]
mod tests;

pub(in crate::hir) mod agent_identity;
#[cfg(test)]
pub(in crate::hir) mod agent_identity_original;
pub(super) mod initial_loan_plans;
mod reuse_lowered;
