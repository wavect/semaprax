//! Output-carrier reservation for the final uncached core retry.

use crate::diagnostic::Diagnostic;

use super::reserve_builder_structure;
use super::{hir, WorkspaceResolvedModule};
use std::collections::BTreeMap;

pub(super) fn reserve_workspace_module_carrier(count: usize) -> Result<(), Vec<Diagnostic>> {
    reserve_builder_structure(
        count
            // Empty private signature, Agent and invariant facts must not change frozen
            // scalar graph accounting. Nonempty carriers are charged separately.
            .checked_mul(
                std::mem::size_of::<WorkspaceResolvedModule>()
                    - std::mem::size_of::<BTreeMap<String, (hir::DeclarationKind, hir::TypeFacts)>>(
                    )
                    - std::mem::size_of::<Vec<hir::ResolvedAgentDeclaration>>()
                    - std::mem::size_of::<Vec<hir::ResolvedFunction>>(),
            )
            .ok_or_else(|| {
                vec![super::limit_error(
                    "builder_bytes",
                    super::active_builder_limit(),
                )]
            })?,
    )
}

fn limit_error() -> Vec<Diagnostic> {
    vec![super::limit_error(
        "builder_bytes",
        super::active_builder_limit(),
    )]
}

fn output_carrier<T>(
    selected: usize,
    fixed_element_bytes: usize,
) -> Result<Vec<T>, Vec<Diagnostic>> {
    let reserved = selected
        .checked_mul(fixed_element_bytes)
        .ok_or_else(limit_error)?;
    reserve_builder_structure(reserved)?;
    let retained = Vec::with_capacity(selected);
    let actual = retained
        .capacity()
        .checked_mul(fixed_element_bytes)
        .ok_or_else(limit_error)?;
    if actual > reserved {
        reserve_builder_structure(actual - reserved)?;
    }
    Ok(retained)
}

/// The input's live entries have already been charged by the core prebound.
/// Moving its entire allocation creates no replacement. Charge every spare
/// slot at the full physical T size, including sidecar headers in unused slots;
/// the caller's legacy fixed-element allowance is only the replacement price.
fn reuse_full_carrier<T>(
    length: usize,
    capacity: usize,
    selected: usize,
    replacement_element_bytes: usize,
) -> Result<bool, Vec<Diagnostic>> {
    if selected != length {
        return Ok(false);
    }
    let spare = capacity.checked_sub(length).ok_or_else(limit_error)?;
    if spare == 0 {
        return Ok(true);
    }
    let bytes = spare
        .checked_mul(std::mem::size_of::<T>())
        .ok_or_else(limit_error)?;
    let replacement = selected
        .checked_mul(replacement_element_bytes)
        .ok_or_else(limit_error)?;
    if bytes >= replacement {
        return Ok(false);
    }
    reserve_builder_structure(bytes)?;
    Ok(true)
}

/// Move selected entries into a retained output carrier.
///
/// Normal core attempts retain the established full-carrier receipt. The final
/// uncached retry keeps the complete input carrier live and charged until this
/// move finishes, then charges only the new output carrier. When every entry
/// is selected and capacity is exact, move the already-charged carrier itself:
/// no second allocation occurs. Small spare capacity may also retain that
/// carrier when its complete physical slots are explicitly charged for less
/// than a replacement. Unselected entries always compact. `keep` is an `Fn`:
/// the final retry counts and moves the same selection without accepting a
/// stateful predicate as accounting evidence.
pub(super) fn filter_owned_vec<T>(
    items: Vec<T>,
    keep: impl Fn(&T) -> bool,
    retained_output_only: bool,
) -> Result<Vec<T>, Vec<Diagnostic>> {
    if !retained_output_only {
        reserve_builder_structure(
            items
                .len()
                .checked_mul(std::mem::size_of::<T>())
                .ok_or_else(limit_error)?,
        )?;
        return Ok(items.into_iter().filter(|item| keep(item)).collect());
    }

    let selected = items.iter().filter(|item| keep(*item)).count();
    if reuse_full_carrier::<T>(
        items.len(),
        items.capacity(),
        selected,
        std::mem::size_of::<T>(),
    )? {
        return Ok(items);
    }
    let mut retained = output_carrier::<T>(selected, std::mem::size_of::<T>())?;
    for item in items {
        if keep(&item) {
            retained.push(item);
        }
    }
    debug_assert_eq!(retained.len(), selected);
    Ok(retained)
}

/// Legacy retention counter contract: every input fixed carrier and sidecar,
/// including entries later filtered out. Sharing does not change this debit.
/// The fixed amount can cover a smaller physical selection carrier in the same
/// receiving call; it is not evidence that a second HIR allocation occurred.
pub(super) fn reserve_full_input<T>(
    items: &[T],
    fixed_element_bytes: usize,
    mut extra_owned_bytes: impl FnMut(&T) -> Result<usize, Vec<Diagnostic>>,
) -> Result<usize, Vec<Diagnostic>> {
    let fixed = items
        .len()
        .checked_mul(fixed_element_bytes)
        .ok_or_else(limit_error)?;
    let mut bytes = fixed;
    for item in items {
        bytes = bytes
            .checked_add(extra_owned_bytes(item)?)
            .ok_or_else(limit_error)?;
    }
    reserve_builder_structure(bytes)?;
    Ok(fixed)
}

/// Move selected entries and account their loan-plan sidecars.
pub(super) fn filter_owned_vec_accounted<T>(
    items: Vec<T>,
    fixed_element_bytes: usize,
    mut extra_owned_bytes: impl FnMut(&T) -> Result<usize, Vec<Diagnostic>>,
    keep: impl Fn(&T) -> bool,
    retained_output_only: bool,
) -> Result<Vec<T>, Vec<Diagnostic>> {
    if !retained_output_only {
        reserve_full_input(&items, fixed_element_bytes, extra_owned_bytes)?;
        return Ok(items.into_iter().filter(|item| keep(item)).collect());
    }

    let mut selected = 0usize;
    let mut sidecars = 0usize;
    for item in &items {
        if keep(item) {
            selected = selected.checked_add(1).ok_or_else(limit_error)?;
            sidecars = sidecars
                .checked_add(extra_owned_bytes(item)?)
                .ok_or_else(limit_error)?;
        }
    }
    crate::bounded_output::with_reservation_stage(
        crate::bounded_output::ReservationStage::RetainedLoanSidecars,
        || reserve_builder_structure(sidecars),
    )?;
    if reuse_full_carrier::<T>(items.len(), items.capacity(), selected, fixed_element_bytes)? {
        return Ok(items);
    }
    let mut retained = output_carrier::<T>(selected, fixed_element_bytes)?;
    for item in items {
        if keep(&item) {
            retained.push(item);
        }
    }
    debug_assert_eq!(retained.len(), selected);
    Ok(retained)
}

/// Keep inert legacy inventory; execution metadata follows the actual linked
/// module closure, whose original functions are retained together.
pub(super) fn project_agents(
    modules: &[WorkspaceResolvedModule],
    linked: &hir::ResolvedProgram,
) -> Result<Vec<hir::ResolvedAgentDeclaration>, Vec<Diagnostic>> {
    let selected = || {
        modules.iter().flat_map(|module| {
            module.agents.iter().filter(move |agent| {
                !agent.has_execution_metadata()
                    || agent.execution_functions_present(&linked.functions)
            })
        })
    };
    clone_agents(selected)
}

fn clone_agents<'a, I: Iterator<Item = &'a hir::ResolvedAgentDeclaration>>(
    selected: impl Fn() -> I,
) -> Result<Vec<hir::ResolvedAgentDeclaration>, Vec<Diagnostic>> {
    let count = selected()
        .try_fold(0usize, |count, _| count.checked_add(1))
        .ok_or_else(limit_error)?;
    let mut retained = output_carrier::<hir::ResolvedAgentDeclaration>(
        count,
        std::mem::size_of::<hir::ResolvedAgentDeclaration>(),
    )?;
    reserve_agent_execution_payloads(selected())?;
    for agent in selected() {
        retained.push(agent.clone());
    }
    retained.sort_by(|left, right| {
        left.stable_id
            .as_str()
            .as_bytes()
            .cmp(right.stable_id.as_str().as_bytes())
    });
    Ok(retained)
}

fn reserve_agent_execution_payloads<'a>(
    agents: impl Iterator<Item = &'a hir::ResolvedAgentDeclaration>,
) -> Result<(), Vec<Diagnostic>> {
    let mut bytes = 0usize;
    let mut add = |amount: usize| -> Result<(), Vec<Diagnostic>> {
        bytes = bytes.checked_add(amount).ok_or_else(limit_error)?;
        Ok(())
    };
    for agent in agents {
        for value in [
            agent.stable_id.as_str(),
            &agent.name,
            &agent.runtime_v1_json,
        ] {
            add(value.len())?;
        }
        for role in &agent.types {
            add(std::mem::size_of_val(role))?;
            add(role.stable_id.as_str().len())?;
        }
        for operation in &agent.operations {
            add(std::mem::size_of_val(operation))?;
            add(operation.stable_id.as_str().len())?;
        }
        if let Some(binding) = &agent.model_wait {
            add(std::mem::size_of_val(binding.as_ref()))?;
            add(binding.helper_id.as_str().len())?;
        }
        add(agent
            .source_association_owned_bytes()
            .ok_or_else(limit_error)?)?;
    }
    reserve_builder_structure(bytes)
}

#[cfg(test)]
mod agent_execution_tests {
    use super::*;

    #[test]
    fn cloned_agent_carriers_charge_actual_fixed_and_optional_bytes_at_exact_limits() {
        let text = format!(
            "{}\n@id(\"helper\") fn wait(value:i64)->i64 {{value}}",
            crate::parser::agent_embedded_tests::source().replace(
                "runtime_v1",
                "model_wait_v1 { propose = \"helper\"; } runtime_v1"
            )
        );
        let ast = crate::check(&text, "agent-charge.spx").unwrap();
        let resolved = crate::hir::resolve(&ast).unwrap();
        let original = resolved.agents[0].clone();
        for with_helper in [false, true] {
            let mut agent = original.clone();
            if !with_helper {
                agent.model_wait = None;
            }
            let mut expected = std::mem::size_of_val(&agent)
                + agent.stable_id.as_str().len()
                + agent.name.len()
                + agent.runtime_v1_json.len();
            for role in &agent.types {
                expected += std::mem::size_of_val(role) + role.stable_id.as_str().len();
            }
            for operation in &agent.operations {
                expected += std::mem::size_of_val(operation) + operation.stable_id.as_str().len();
            }
            expected += agent.source_association_owned_bytes().unwrap();
            if with_helper {
                expected +=
                    std::mem::size_of::<hir::ResolvedAgentModelWaitBinding>() + "helper".len();
            }
            for count in [1, 3] {
                let (result, overflow, used) =
                    crate::bounded_output::with_limit_usage(usize::MAX, || {
                        clone_agents(|| std::iter::repeat_n(&agent, count))
                    });
                let retained = result.unwrap();
                assert!(!overflow);
                assert_eq!(retained.len(), count);
                assert_eq!(
                    used,
                    expected * count
                        + (retained.capacity() - count) * std::mem::size_of_val(&agent)
                );
                assert!(retained.iter().all(|copy| copy == &agent));
                let (result, overflow, exact) =
                    crate::bounded_output::with_limit_usage(used, || {
                        clone_agents(|| std::iter::repeat_n(&agent, count))
                    });
                assert_eq!(result.unwrap().capacity(), retained.capacity());
                assert!(!overflow);
                assert_eq!(exact, used);
                let (result, overflow, _) =
                    crate::bounded_output::with_limit_usage(used - 1, || {
                        clone_agents(|| std::iter::repeat_n(&agent, count))
                    });
                assert_eq!(result.unwrap_err()[0].code, "SPX-G171");
                assert!(overflow);
            }
        }
    }
}

#[cfg(test)]
#[path = "retained_vectors/carrier_tests.rs"]
mod carrier_tests;
