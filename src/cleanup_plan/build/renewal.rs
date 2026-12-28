use super::*;
#[cfg(test)]
mod join_trace;
const TEMPORARY_HELP: &str = "an owned value was created after the replaced one on only one path; name that value with `let` before the branch, then assign the replacement";
const OUTCOME_HELP: &str = "one path moves an owning variant, such as `Option<string>`, and the other keeps it; take it on every path, as in `if keep { note } else { let rest = note; None }`";
impl PlanBuilder<'_> {
    pub(super) fn merge_states(
        &self,
        left: &FlowState,
        right: &FlowState,
    ) -> Result<FlowState, Diagnostic> {
        if left.renewals != right.renewals {
            return Err(plan_error(
                "branch join has conflicting renewal reservations",
            ));
        }
        // Both branches start from one state. A live history names each flag
        // once (checked below), so the shared prefix is one chain that every
        // later flag follows: only the flags the branches changed need ordering.
        let shared = left
            .live_order
            .iter()
            .zip(&right.live_order)
            .take_while(|(left, right)| left == right)
            .count();
        let (prefix, left_tail) = left.live_order.split_at(shared);
        let right_tail = &right.live_order[shared..];
        let flags = left_tail
            .iter()
            .chain(right_tail)
            .copied()
            .collect::<BTreeSet<_>>();
        let mut successors = flags
            .iter()
            .map(|flag| (*flag, BTreeSet::new()))
            .collect::<BTreeMap<_, _>>();
        let mut indegree = flags
            .iter()
            .map(|flag| (*flag, 0_u32))
            .collect::<BTreeMap<_, _>>();
        for history in [left_tail, right_tail] {
            for pair in history.windows(2) {
                if successors
                    .get_mut(&pair[0])
                    .expect("joined flag is indexed")
                    .insert(pair[1])
                {
                    *indegree.get_mut(&pair[1]).expect("joined flag is indexed") += 1;
                }
            }
        }
        let mut ready = indegree
            .iter()
            .filter_map(|(flag, degree)| (*degree == 0).then_some(*flag))
            .collect::<BTreeSet<_>>();
        let mut live_order = Vec::with_capacity(shared + flags.len());
        live_order.extend_from_slice(prefix);
        while let Some(flag) = ready.pop_first() {
            live_order.push(flag);
            for successor in successors[&flag].iter().copied() {
                let degree = indegree
                    .get_mut(&successor)
                    .expect("joined flag is indexed");
                *degree -= 1;
                if *degree == 0 {
                    ready.insert(successor);
                }
            }
        }
        if live_order.len() != shared + flags.len()
            || repeats(prefix, left_tail)
            || repeats(prefix, right_tail)
        {
            let error = plan_error("branch join has conflicting cleanup initialization histories");
            #[cfg(test)]
            let error = error.with_help(join_trace::describe(self, left, right));
            #[cfg(not(test))]
            let error = error.with_help(TEMPORARY_HELP);
            return Err(error);
        }
        let left_variants = left
            .conditional_variants
            .iter()
            .map(|variant| (&variant.root, variant))
            .collect::<BTreeMap<_, _>>();
        let right_variants = right
            .conditional_variants
            .iter()
            .map(|variant| (&variant.root, variant))
            .collect::<BTreeMap<_, _>>();
        if left_variants.len() != left.conditional_variants.len()
            || right_variants.len() != right.conditional_variants.len()
            || left_variants.keys().ne(right_variants.keys())
        {
            return Err(
                plan_error("branch join disagrees on conditional variant roots")
                    .with_help(OUTCOME_HELP),
            );
        }
        let mut conditional_variants = Vec::with_capacity(left_variants.len());
        for (root, left_variant) in left_variants {
            let right_variant = right_variants[root];
            if left_variant.variant != right_variant.variant {
                return Err(plan_error(
                    "branch join disagrees on conditional variant identity",
                ));
            }
            let left_cases = left_variant
                .cases
                .iter()
                .map(|(case, flags)| (case, flags))
                .collect::<BTreeMap<_, _>>();
            let right_cases = right_variant
                .cases
                .iter()
                .map(|(case, flags)| (case, flags))
                .collect::<BTreeMap<_, _>>();
            let domain = self
                .program
                .declarations
                .variant_cases(&left_variant.variant)
                .ok_or_else(|| plan_error("branch join variant has no closed case domain"))?;
            let mut cases = Vec::new();
            for declared_case in domain {
                let left_flags = left_cases.get(&declared_case.id).copied();
                let right_flags = right_cases.get(&declared_case.id).copied();
                let flags = match (left_flags, right_flags) {
                    (Some(left_flags), Some(right_flags)) if left_flags == right_flags => {
                        left_flags
                    }
                    (Some(left_flags), Some(right_flags)) if left_flags.is_empty() => right_flags,
                    (Some(left_flags), Some(right_flags)) if right_flags.is_empty() => left_flags,
                    (Some(_), Some(_)) => {
                        return Err(plan_error(
                            "branch join disagrees on conditional case payload liveness",
                        ));
                    }
                    (Some(flags), None) | (None, Some(flags)) => flags,
                    (None, None) => continue,
                };
                cases.push((declared_case.id.clone(), flags.clone()));
            }
            if cases.len()
                != left_cases
                    .keys()
                    .chain(right_cases.keys())
                    .collect::<BTreeSet<_>>()
                    .len()
            {
                return Err(plan_error(
                    "branch join conditional state references a foreign case",
                ));
            }
            conditional_variants.push(ConditionalFlowVariant {
                root: root.clone(),
                variant: left_variant.variant.clone(),
                cases,
            });
        }
        Ok(FlowState {
            renewals: left.renewals.clone(),
            live_order,
            conditional_variants,
        })
    }
}

/// Whether one joined history names a flag twice. Histories mostly rise, and a
/// rising prefix below the later flags needs no set.
fn repeats(prefix: &[LivenessFlagId], tail: &[LivenessFlagId]) -> bool {
    let rising = prefix.windows(2).all(|pair| pair[0] < pair[1])
        && prefix
            .last()
            .is_none_or(|last| tail.iter().all(|flag| last < flag));
    let named = if rising { &[] } else { prefix };
    named.iter().chain(tail).collect::<BTreeSet<_>>().len() != named.len() + tail.len()
}

impl PlanBuilder<'_> {
    /// Whether the renewed owner holds only data it owns, by the element
    /// families that a same-owner update admits: scalars, `Bytes`, `string`,
    /// scalar rows, and records of those. None can hold a view, a callable or a
    /// handle into another owner, so an owner created for the new value may be
    /// released before the renewed one. Text moved into it is no longer live.
    fn renews_owned_data(&self, at: &ExpressionId) -> bool {
        let Some(binding) = self.renewal_binding(at) else {
            return false;
        };
        let declarations = &self.program.declarations;
        match &binding.ty {
            ResolvedType::Bytes | ResolvedType::String => true,
            ResolvedType::Nominal {
                declaration,
                arguments,
            } if declaration.as_str() == crate::prelude::VEC_ID => {
                matches!(arguments.as_slice(), [element]
                if crate::vec_ops::resolved_vec_element_is_admitted(element)
                    || crate::hir::owned_leaf_collection::vec_element_admitted(
                        declarations, element,
                    )
                    || crate::hir::owned_leaf_collection::runtime_element(
                        declarations, element,
                    ))
            }
            ty => crate::hir::iterator_loop::is_owner_renewal_record(declarations, ty),
        }
    }
    pub(super) fn reserve_statement_renewal(
        &mut self,
        statement: &ResolvedStatement,
        block: BlockId,
        state: &mut FlowState,
        region: CleanupRegionId,
    ) -> Result<(), Diagnostic> {
        let ResolvedStatement::Assign {
            binding,
            field: None,
            value,
            ..
        } = statement
        else {
            return Ok(());
        };
        if !matches!(
            self.schema,
            super::super::CLEANUP_PLAN_SCHEMA_V12
                | super::super::CLEANUP_PLAN_SCHEMA_V13
                | super::super::CLEANUP_PLAN_SCHEMA_V15
                | super::super::CLEANUP_PLAN_SCHEMA_V16
                | super::super::CLEANUP_PLAN_SCHEMA_V17
                | super::super::CLEANUP_PLAN_SCHEMA_V19
                | super::super::CLEANUP_PLAN_SCHEMA_V18
        ) || self.renewal_binding(&value.id).is_none()
        {
            return Ok(());
        }
        let place = self
            .binding_slot(binding, region)?
            .ok_or_else(|| plan_error("renewal has no owned binding slot"))?;
        let flags = self.flags_under(&place);
        if flags.len() != 1
            || !state.live_order.contains(&flags[0])
            || state.renewals.contains_key(&value.id)
            || (!matches!(
                self.schema,
                super::super::CLEANUP_PLAN_SCHEMA_V16
                    | super::super::CLEANUP_PLAN_SCHEMA_V17
                    | super::super::CLEANUP_PLAN_SCHEMA_V19
                    | super::super::CLEANUP_PLAN_SCHEMA_V18
            ) && !state.renewals.is_empty())
        {
            return Err(plan_error(
                "renewal reservation requires one live unreserved owner leaf",
            ));
        }
        state.renewals.insert(
            value.id.clone(),
            super::super::renewal_history::RenewalHistory::new(
                state.live_order.clone(),
                super::super::renewal_profile::owned_rhs_provenance(value).then_some(flags[0]),
            ),
        );
        self.push_transition(
            block,
            CleanupTransition::ReserveRenewal {
                at: value.id.clone(),
                binding: place,
            },
        );
        Ok(())
    }
    pub(super) fn finish_renewal(
        &self,
        at: &ExpressionId,
        destination: &CleanupPlace,
        history: &[LivenessFlagId],
        state: &mut FlowState,
    ) -> Result<(), Diagnostic> {
        if crate::string_ops::replacement::binding(self.function, at).is_some() {
            return self.finish_string_replacement(at, destination, history, state);
        }
        let flags = self.flags_under(destination);
        if flags.len() != 1 {
            return Err(plan_error("renewal destination is not one owner leaf"));
        }
        let flag = flags[0];
        let expected = history
            .iter()
            .filter(|candidate| **candidate != flag)
            .copied()
            .collect::<Vec<_>>();
        let actual = state
            .live_order
            .iter()
            .filter(|candidate| **candidate != flag)
            .copied()
            .collect::<Vec<_>>();
        // Text the new value computed on the way stays live behind the owners
        // that existed at the reservation; those keep their exact order.
        if !actual.starts_with(&expected)
            || actual[expected.len()..]
                .iter()
                .any(|candidate| history.contains(candidate))
            || !history.contains(&flag)
            || !state.live_order.contains(&flag)
            || (actual.len() != expected.len() && !self.renews_owned_data(at))
        {
            return Err(plan_error(
                "renewal changed unrelated cleanup initialization history",
            ));
        }
        let mut published = history.to_vec();
        published.extend_from_slice(&actual[expected.len()..]);
        state.live_order = published;
        state
            .renewals
            .remove(at)
            .ok_or_else(|| plan_error("renewal has no reservation"))?;
        Ok(())
    }
}
