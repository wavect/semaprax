use crate::ast::program_source::{FunctionRef, ProgramSource};
use crate::ast::Type;

/// Recover the authored declaration for a missing-effect suggestion.
pub(super) fn authored(
    program: &dyn ProgramSource,
    caller: &FunctionRef<'_>,
) -> (String, Vec<String>) {
    // A callback helper is checked without its symbolic effect, and again as
    // one instance for each callback. Both stand for one authored function.
    let payload = caller.payload();
    let identity = payload
        .stable_id
        .split_once("#callback[")
        .map_or(payload.stable_id.as_str(), |(template, _)| template);
    let functions = program.functions();
    let template = functions
        .iter()
        .any(|f| {
            f.stable_id
                .strip_prefix(identity)
                .is_some_and(|rest| rest.starts_with("#callback["))
        })
        .then(|| functions.iter().find(|f| f.stable_id == identity))
        .flatten();
    let mut declared = template.map_or(&payload.effects, |f| &f.effects).clone();
    if let Some(template) = template {
        let mut callbacks: Vec<String> = template
            .params
            .iter()
            .filter(|p| matches!(p.ty, Type::Function { .. }))
            .map(|p| format!("callback.{}", p.name))
            .collect();
        callbacks.sort_unstable();
        callbacks.append(&mut declared);
        declared = callbacks;
    }
    let caller_name = template.map_or_else(|| caller.name().to_string(), |f| f.name.clone());
    (caller_name, declared)
}

/// The authored form of a call to a callback instance, such as
/// `step(next, show)`. With two callbacks, also those that have `effect`.
pub(super) fn instance_call(
    program: &dyn ProgramSource,
    callee: &str,
    effect: &str,
) -> Option<(String, Vec<String>)> {
    if !callee.starts_with("_spx_bound_") {
        return None;
    }
    let functions = program.functions();
    let instance = functions.iter().find(|f| f.name == callee)?;
    let (template, targets) = instance
        .stable_id
        .strip_suffix(']')?
        .split_once("#callback[")?;
    let helper = functions.iter().find(|f| f.stable_id == template)?;
    let mut names = Vec::new();
    let mut sources = Vec::new();
    for target in targets.split("][") {
        let callback = functions.iter().find(|f| f.stable_id == target)?;
        if callback.effects.iter().any(|e| e == effect) && !sources.contains(&callback.name) {
            sources.push(callback.name.clone());
        }
        names.push(callback.name.clone());
    }
    if names.len() == 1 {
        sources.clear();
    }
    Some((format!("{}({})", helper.name, names.join(", ")), sources))
}
