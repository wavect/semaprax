//! Finite lexical-control certificates. These carry proof data, not authority.
use super::{
    BlockId, CleanupPlan, CleanupRegionId, CleanupTransition, ExitTarget, ExitTargetId, StorageId,
};
use crate::ast::LexicalExitKind;
use crate::cleanup::LivenessFlagId;
use crate::hir::{ControlTarget, ExpressionId, LoopLatchKind, ResolvedExpr, ResolvedType};

pub const SCHEMA: &str = "semaprax.lexical-control-flow.v1";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoopCertificate {
    pub target: ControlTarget,
    pub condition: ExpressionId,
    pub body: ExpressionId,
    pub latch: LoopLatchKind,
    pub region: CleanupRegionId,
    /// Concrete condition evaluation entry for physical structured execution.
    pub condition_entry: BlockId,
    /// Generated advancement entry; absent for an ordinary While condition.
    pub latch_entry: Option<BlockId>,
    /// Normal completed iteration; distinct from an authored Continue exit.
    pub iteration_end: ExitTargetId,
    pub after: BlockId,
    /// Structural entry inventory. Replay additionally checks its full private
    /// ownership state, including conditional cases and reserved/staged epochs.
    pub entry_order: Vec<LivenessFlagId>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LexicalExitCertificate {
    pub site: ExpressionId,
    pub target: ControlTarget,
    pub kind: LexicalExitKind,
    pub exit: ExitTargetId,
    /// Exact finite generated-advance or postcondition proof entry.
    pub resume: Option<BlockId>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResumeCertificate {
    pub entry: BlockId,
    /// Exact structural block inventory of this finite proof fragment. Replay
    /// reconstructs membership; backends never union or repair it.
    pub blocks: Vec<BlockId>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LexicalControlPlan {
    pub schema: &'static str,
    pub loops: Vec<LoopCertificate>,
    pub exits: Vec<LexicalExitCertificate>,
    pub resumes: Vec<ResumeCertificate>,
    /// Regions whose independently reconstructed flow has no normal endpoint.
    pub abrupt_only_regions: Vec<CleanupRegionId>,
    /// Exact root success exits for the ordinary and each Return domain.
    pub function_success_exits: Vec<ExitTargetId>,
    /// Exact guard contours, independent of physical status selection.
    pub execution_boundaries: Vec<super::ExecutionBoundaryCertificate>,
}

impl CleanupPlan {
    pub fn lexical_resume(&self, entry: BlockId) -> Option<&ResumeCertificate> {
        let control = self.lexical_control.as_deref()?;
        if !matches!(
            self.schema,
            super::CLEANUP_PLAN_SCHEMA_V18 | super::CLEANUP_PLAN_SCHEMA_V19
        ) || control.schema != SCHEMA
        {
            return None;
        }
        let mut matches = control.resumes.iter().filter(|item| item.entry == entry);
        let certificate = matches.next()?;
        if matches.next().is_some() || !certificate.blocks.contains(&entry) {
            return None;
        }
        Some(certificate)
    }

    /// Filter producer transitions by their independently validated finite
    /// proof domain. Ordinary emission excludes all duplicated resume bodies.
    pub fn lexical_block_in_context(&self, entry: Option<BlockId>, block: BlockId) -> bool {
        if let Some(entry) = entry {
            return self
                .lexical_resume(entry)
                .is_some_and(|resume| resume.blocks.contains(&block));
        }
        !self.lexical_control.as_deref().is_some_and(|control| {
            control
                .resumes
                .iter()
                .any(|resume| resume.blocks.contains(&block))
        })
    }

    /// Authenticate the literal formatter's grouped transfer after the backend
    /// has selected transitions from its current lexical execution domain.
    pub(crate) fn authenticate_literal_format_commit<'a>(
        transitions: impl Iterator<Item = &'a CleanupTransition>,
        call: &ExpressionId,
        args: &[ResolvedExpr],
    ) -> Result<(), &'static str> {
        let mut commits = transitions.filter_map(|transition| match transition {
            CleanupTransition::CallCommit {
                call: owner,
                arguments,
            } if owner == call => Some(arguments),
            _ => None,
        });
        let committed = commits
            .next()
            .ok_or("literal format lacks canonical CallCommit")?;
        if commits.next().is_some() {
            return Err("literal format has duplicate CallCommit");
        }
        let expected = args
            .iter()
            .enumerate()
            .filter(|(_, argument)| argument.ty == ResolvedType::String);
        if committed.len() != expected.clone().count() {
            return Err("literal format CallCommit ownership disagrees");
        }
        for (transfer, (index, argument)) in committed.iter().zip(expected) {
            let index = index as u32;
            if transfer.parameter_index != index
                || !transfer.source.projections.is_empty()
                || !matches!(&transfer.source.storage,
                    StorageId::CallArgument { call: owner, parameter_index, value_expression }
                    if owner == call && *parameter_index == index && value_expression == &argument.id)
            {
                return Err("literal format CallCommit is not source-authenticated");
            }
        }
        Ok(())
    }

    pub fn lexical_loop(&self, condition: &ExpressionId) -> Option<&LoopCertificate> {
        let control = self.lexical_control.as_deref()?;
        if !matches!(
            self.schema,
            super::CLEANUP_PLAN_SCHEMA_V18 | super::CLEANUP_PLAN_SCHEMA_V19
        ) || control.schema != SCHEMA
        {
            return None;
        }
        let mut matches = control
            .loops
            .iter()
            .filter(|item| &item.condition == condition);
        let certificate = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        match &certificate.target {
            ControlTarget::Loop { site, .. } if site == condition => Some(certificate),
            _ => None,
        }
    }

    /// Exact lookup after ordinary HIR/plan validation. A duplicate site or
    /// noncanonical exit index fails closed even for an unvalidated caller.
    pub fn lexical_exit(
        &self,
        site: &ExpressionId,
    ) -> Option<(&LexicalExitCertificate, &ExitTarget)> {
        let control = self.lexical_control.as_deref()?;
        if !matches!(
            self.schema,
            super::CLEANUP_PLAN_SCHEMA_V18 | super::CLEANUP_PLAN_SCHEMA_V19
        ) || control.schema != SCHEMA
        {
            return None;
        }
        let mut matches = control.exits.iter().filter(|exit| &exit.site == site);
        let certificate = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        let exit = self.exits.get(certificate.exit.0 as usize)?;
        (exit.id == certificate.exit).then_some((certificate, exit))
    }
}

impl CleanupPlan {
    /// Exact scope completion for the selected finite execution domain. No
    /// finalizer vectors are combined, sorted, or reconstructed downstream.
    pub fn lexical_scope_end(
        &self,
        region: CleanupRegionId,
        resume: Option<BlockId>,
    ) -> Option<&ExitTarget> {
        if !matches!(
            self.schema,
            super::CLEANUP_PLAN_SCHEMA_V18 | super::CLEANUP_PLAN_SCHEMA_V19
        ) {
            if resume.is_some() {
                return None;
            }
            let scope = self.regions.get(region.0 as usize)?;
            let exit = self.exits.get(scope.normal_scope_end.0 as usize)?;
            return (scope.id == region && exit.id == scope.normal_scope_end).then_some(exit);
        }
        let mut ends = self.exits.iter().filter(|exit| {
            exit.leaves_regions.as_slice() == [region]
                && matches!(exit.continuation, super::ExitContinuation::Continue(_))
                && self.lexical_block_in_context(resume, exit.from)
        });
        let end = ends.next()?;
        if ends.next().is_some() {
            None
        } else {
            Some(end)
        }
    }
}
