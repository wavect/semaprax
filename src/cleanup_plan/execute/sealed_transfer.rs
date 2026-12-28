//! Moving an owning `Option` or `Result` into a record field and out of it.
use super::*;

impl Executor<'_> {
    /// The expression whose decision selects the case of one whole variable.
    pub(super) fn variable_decision(
        &self,
        storage: &StorageId,
    ) -> Result<ExpressionId, CleanupExecutionError> {
        match storage {
            StorageId::Value(value) => self
                .scenario
                .variant_cases
                .keys()
                .find(|expression| expression.as_str() == value.as_str())
                .cloned()
                .ok_or_else(|| invariant("conditional entry has no value-identity case decision")),
            StorageId::Temporary(expression) => Ok(expression.clone()),
            StorageId::CallArgument {
                value_expression, ..
            } => Ok(value_expression.clone()),
            StorageId::ProvisionalResult => Err(invariant(
                "provisional result cannot be a conditional entry parameter",
            )),
        }
    }

    fn is_sealed(&self, place: &CleanupPlace, flags: &BTreeSet<LivenessFlagId>) -> bool {
        !place.projections.is_empty()
            && flags.len() == 1
            && flags.iter().all(|flag| {
                self.leaves[flag].place == *place
                    && self.leaves[flag].lifecycle.as_str()
                        == crate::cleanup::VARIANT_DROP_LIFECYCLE_ID
            })
    }

    /// Runs the transfer when exactly one end is a sealed field. The sealed
    /// leaf is live for every case; the variable has the leaves of one.
    pub(super) fn transfer_sealed(
        &mut self,
        source: &CleanupPlace,
        destination: &CleanupPlace,
        variant: &DeclarationId,
    ) -> Result<bool, CleanupExecutionError> {
        let source_flags = self.flags_under(source)?;
        let destination_flags = self.flags_under(destination)?;
        let opens = self.is_sealed(source, &source_flags);
        if opens == self.is_sealed(destination, &destination_flags) {
            return Ok(false);
        }
        if !destination_flags.is_disjoint(&self.live) {
            return Err(invariant("outcome transfer initializes a live destination"));
        }
        if opens {
            if !source_flags.is_subset(&self.live) {
                return Err(invariant("outcome transfer reads a dead record field"));
            }
            let decision = self.variable_decision(&destination.storage)?;
            let actual = self
                .scenario
                .variant_cases
                .get(&decision)
                .cloned()
                .ok_or_else(|| CleanupExecutionError::MissingVariantDecision(decision.clone()))?;
            let cases = self
                .program
                .declarations
                .variant_cases(variant)
                .ok_or_else(|| invariant("opened outcome names a non-variant"))?;
            if !cases.iter().any(|case| case.id == actual) {
                return Err(CleanupExecutionError::InvalidVariantDecision {
                    scrutinee: decision,
                    case: actual,
                });
            }
            let prefix = destination.projected(actual).projections;
            self.used_variant_cases.insert(decision);
            let payload = destination_flags
                .into_iter()
                .filter(|flag| self.leaves[flag].place.projections.starts_with(&prefix))
                .collect::<Vec<_>>();
            self.live.extend(payload);
        } else {
            self.live.extend(destination_flags);
        }
        self.live.retain(|flag| !source_flags.contains(flag));
        Ok(true)
    }
}

pub(super) fn record_arm(
    program: &ResolvedProgram,
    declaration: &DeclarationId,
    ty: &ResolvedType,
    arm: &hir::ResolvedMatchArm,
) -> bool {
    matches!(&arm.pattern, hir::ResolvedMatchPattern::Record { record, instance, .. }
        if record == declaration && instance == ty && program.types.iter().any(|item|
            item.id == *record && matches!(item.kind, ResolvedTypeDeclarationKind::Record { .. })))
}

#[cfg(test)]
mod tests;
