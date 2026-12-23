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
    if refusal.code == "SPX-H006" && refusal.span.is_some() && refusal.path.is_none() {
        refusal.at_path(program.path())
    } else {
        refusal
    }
}

/// The cleanup check of each function has a fixed work limit, which only a
/// very large function reaches. That is a size limit of the source like its
/// nesting depth, not a defect of the plan, so it carries the same code.
fn capacity_refusal(refusal: Diagnostic, function: &ResolvedFunction) -> Diagnostic {
    if !["cleanup replay work budget exhausted", "the global budget"]
        .iter()
        .any(|limit| refusal.message.contains(limit))
    {
        return refusal;
    }
    let message = format!(
        "function `{}` exceeds the admitted cleanup work: too many branches and owned values to check at once",
        function.id
    );
    Diagnostic {
        code: "SPX-P207",
        message: message.into(),
        ..refusal
    }
    .with_help("move part of its body into a helper function")
}

include!("resolve_program_methods.rs");

#[cfg(test)]
mod tests;

pub(in crate::hir) mod agent_identity;
#[cfg(test)]
pub(in crate::hir) mod agent_identity_original;
pub(super) mod initial_loan_plans;
mod reuse_lowered;
