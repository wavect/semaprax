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

/// A placed internal refusal also names the file, like any source diagnostic.
fn refused_in(program: &dyn super::ProgramSource, refusal: Diagnostic) -> Diagnostic {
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
        return refused_in(program, refusal);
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
        return refusal;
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
