//! Construction retains its completed index; validation lends one sealed demand frontier.
use super::*;
use crate::cleanup_plan::renewal_profile::ordinary::Family;
#[derive(Clone, Copy)]
pub(in crate::cleanup_plan::build) enum OrdinaryView<'a> {
    Construction(&'a ModuleIndex<'a>),
    Validation(&'a dyn crate::loop_calls::byte_writer::validation_frontier::Ordinary<'a>),
}
impl<'a> OrdinaryView<'a> {
    /// Every exit lists all owners it releases, and construction keeps the plans
    /// of the whole program. Validation rebuilds one bounded plan at a time.
    pub(in crate::cleanup_plan::build) fn pay_finalizers(
        self,
        count: usize,
    ) -> Result<(), Diagnostic> {
        match self {
            Self::Construction(index) if !index.pay_finalizers(count) => Err(plan_error(
                "the finalizer census exceeds the admitted count",
            )),
            _ => Ok(()),
        }
    }
    /// Whether construction only counts the finalizers of its failure exits.
    pub(in crate::cleanup_plan::build) fn counts_finalizers(self) -> bool {
        matches!(self, Self::Construction(index) if index.counts_finalizers())
    }
    pub(super) fn has(
        self,
        program: &ResolvedProgram,
        function: &ResolvedFunction,
        family: Family,
    ) -> bool {
        match self {
            Self::Construction(index) => index.ordinary_has(program, function, family),
            Self::Validation(current) => current.matches(program, function) && current.has(family),
        }
    }
    pub(super) fn at(
        self,
        program: &ResolvedProgram,
        function: &ResolvedFunction,
        at: &ExpressionId,
    ) -> Option<(&'a ResolvedBinding, u8)> {
        match self {
            Self::Construction(index) => index.ordinary_at(program, function, at),
            Self::Validation(current) => current
                .matches(program, function)
                .then(|| current.binding(at))
                .flatten()
                .map(|binding| (binding, 0)),
        }
    }
}
