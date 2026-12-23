//! SPX-LINT019: a declared effect of the host that nothing in the function needs.
//!
//! Callers must declare every effect of the function too, so one entry too many
//! spreads authority. An effect with a name of the program itself is a promise
//! of its author and stays silent.
use super::unread::Functions;
use super::{checked_functions, Advice, CheckedModule, Program, Rule};
use semaprax::hir::{self, ResolvedExprKind as E};
use semaprax::project::operation_effects;
use std::collections::BTreeSet;

pub(super) fn collect(
    program: &Program,
    checked: &CheckedModule<'_>,
    functions: &Functions<'_>,
    found: &mut Vec<Advice>,
) {
    // The end of a resource may need an effect that no call shows.
    if functions.resources {
        return;
    }
    for (function, checked) in checked_functions(program, checked) {
        if function.name == "main"
            || function.yields.is_some()
            || functions.imported.contains(checked.id.as_str())
        {
            continue;
        }
        let mut needed = BTreeSet::new();
        let mut known = true;
        hir::function_value::walk(checked, |expr| {
            if let Some(effects) = operation_effects(expr) {
                needed.extend(effects);
            } else if let Some(called) = functions.called(expr) {
                known &= called.yields.is_none();
                needed.extend(called.effects.iter().map(String::as_str));
            } else if matches!(expr.kind, E::Call { .. }) {
                known &= functions.effectless(expr);
            } else if matches!(expr.kind, E::NativeRustImportCall(_)) {
                known = false;
            }
        });
        let unused: Vec<_> = checked
            .effects
            .iter()
            .map(String::as_str)
            .filter(|effect| host(effect) && !needed.contains(effect))
            .collect();
        if known && !unused.is_empty() {
            let list: Vec<_> = unused.iter().map(|effect| format!("`{effect}`")).collect();
            found.push(Advice {
                rule: Rule::Effect,
                span: function.name_span,
                subject: unused.join(","),
                message: format!(
                    "`{}` declares {}, but nothing in it needs {}",
                    function.name,
                    list.join(" and "),
                    if unused.len() == 1 { "it" } else { "them" }
                ),
                help: "remove the effect from `uses`, here and where only this function needs it"
                    .into(),
            });
        }
    }
}

/// Only an operation of the compiler can need an effect of these groups.
fn host(effect: &str) -> bool {
    ["process.", "fs.", "network."]
        .iter()
        .any(|group| effect.starts_with(group))
}
