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
    let callback = template.and_then(|f| {
        let mut params = f.params.iter();
        params.find(|p| matches!(p.ty, Type::Function { .. }))
    });
    if let Some(callback) = callback {
        declared.insert(0, format!("callback.{}", callback.name));
    }
    let caller_name = template.map_or_else(|| caller.name().to_string(), |f| f.name.clone());
    (caller_name, declared)
}
