//! Only a record-returning convention opts into a row transformation.
//! The existing scalar projection owns e.g. task_action_count -> i64.
use super::{default_policy_kind, kind, scalar, shape_error, Entity, Function, Kind, Type};
use crate::diagnostic::Diagnostic;
use std::collections::BTreeMap;

fn verb_name(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name.split('_').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

pub(super) fn classify(
    function: &Function,
    entities: &[Entity],
    index: usize,
    suffix: &str,
    enums: &BTreeMap<String, Vec<String>>,
) -> Result<Kind, Diagnostic> {
    let owner = &entities[index];
    let ordinary = kind(owner, suffix);
    if !function.name.contains("_action_") || scalar(&function.return_type, enums).is_some() {
        return Ok(ordinary);
    }
    let mut candidates = entities.iter().enumerate().filter(|(_, e)| {
        [e.path.as_str(), &e.name.to_ascii_lowercase()]
            .iter()
            .any(|prefix| {
                function
                    .name
                    .strip_prefix(*prefix)
                    .is_some_and(|s| s.starts_with("_action_"))
            })
    });
    let Some((candidate, _)) = candidates.next() else {
        // A route itself may contain "_action_", e.g. LogActionItem.
        return Ok(ordinary);
    };
    const HELP: &str = "use <snake_case_entity>_action_<verb> with lowercase words separated by single underscores, exact row fields and a direct literal of the same record; only requires clauses are supported";
    let error = |reason: &str| {
        shape_error(
            format!("invalid action `{}`: {reason}", function.name),
            function.name_span,
            HELP,
        )
    };
    let Some(verb) = suffix.strip_prefix("action_") else {
        return Err(error("a longer entity prefix shadows the action"));
    };
    if !verb_name(verb)
        || ordinary != Kind::Computed
        || default_policy_kind(&function.name).is_some()
        || !function
            .name
            .starts_with(&format!("{}_action_", owner.path))
        || candidate != index
        || candidates.next().is_some()
        || owner.fields.iter().any(|f| f.name == suffix)
    {
        return Err(error("ambiguous or noncanonical action name"));
    }
    if !matches!(&function.return_type, Type::Named { name, arguments }
        if name == &owner.name && arguments.is_empty())
    {
        return Err(error("the result must be the owning record"));
    }
    if !function.ensures.is_empty() || function.yields.is_some() || function.follows.is_some() {
        return Err(error("unsupported postcondition or protocol"));
    }
    Ok(Kind::Action(verb.to_owned()))
}
