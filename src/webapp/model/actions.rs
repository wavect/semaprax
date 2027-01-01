//! Only a record-returning convention opts into a row transformation.
//! The existing scalar projection owns e.g. task_action_count -> i64.
use super::{
    default_policy_kind, kind, scalar, shape_error, Entity, Function, Kind, Program, Type,
};
use crate::diagnostic::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn verb_name(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name.split('_').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// Only non-field action parameters can introduce request data. Reserve
/// reference and authority spellings even when no such entity exists.
pub(super) fn input_name(name: &str) -> bool {
    name.strip_prefix("input_").is_some_and(|suffix| {
        verb_name(suffix)
            && !matches!(suffix, "id" | "me" | "actor" | "password")
            && !suffix.ends_with("_id")
            && !suffix.starts_with("my_")
    })
}

/// `route` is the declared path that replaces the automatic action URL.
pub(super) fn emit(
    entity: &mut Entity,
    verb: &str,
    params: &[super::Bound],
    body: &str,
    route: Option<String>,
) {
    use super::super::{emit, translate::js_string};
    let mut inputs = Vec::new();
    let mut fields = Vec::new();
    let mut keys = Vec::new();
    // Action binding admits only exact row fields and explicit inputs.
    for input in params.iter().filter(|binding| !binding.field) {
        inputs.push(emit::descriptor(&input.name, &input.ty, None));
        keys.push(emit::api_field(&input.name, &input.ty, None));
        fields.push(super::Field {
            name: input.name.clone(),
            ty: input.ty.clone(),
            reference: None,
        });
    }
    entity.action_inputs.push((verb.to_owned(), fields));
    let metadata = if inputs.is_empty() {
        String::new()
    } else {
        format!("inputs: [{}], ", inputs.join(", "))
    };
    entity.actions.push(format!(
        "{{ name: {}, {metadata}apply: {body} }}",
        js_string(verb)
    ));
    let path = route.unwrap_or_else(|| format!("/api/{}/<id>/actions/{verb}", entity.path));
    entity
        .summary
        .push(format!("action POST {path} {{{}}}", keys.join(", ")));
}

pub(super) fn classify(
    function: &Function,
    entities: &[Entity],
    index: usize,
    suffix: &str,
    enums: &BTreeMap<String, Vec<String>>,
    changes: &BTreeSet<&str>,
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
    const HELP: &str = "use <snake_case_entity>_action_<verb> with lowercase words separated by single underscores, exact row fields or explicit input_<name> values and a direct literal of the same record or <Entity>Changes; postconditions may read result fields directly";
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
    let partial = match &function.return_type {
        Type::Named { name, arguments } if arguments.is_empty() && *name == owner.name => false,
        Type::Named { name, arguments }
            if arguments.is_empty()
                && changes.contains(name.as_str())
                && name.strip_suffix("Changes") == Some(owner.name.as_str()) =>
        {
            true
        }
        _ => return Err(error("the result must belong to the owning record")),
    };
    if function.yields.is_some() || function.follows.is_some() {
        return Err(error("unsupported action protocol"));
    }
    Ok(Kind::Action {
        verb: verb.to_owned(),
        partial,
    })
}

/// Only an action on the matching owner can opt a record out of storage.
/// Check dependencies before any route disappears. Classify each action
/// separately afterwards, including ordinary name and permission checks.
pub(super) fn changes<'p>(
    program: &'p Program,
    entities: &[Entity],
    enums: &BTreeMap<String, Vec<String>>,
) -> Result<BTreeSet<&'p str>, Vec<Diagnostic>> {
    const HELP: &str = "use a dedicated <Entity>Changes record without invariants, containing one or more exact stored fields of the same entity";
    let mut hidden = BTreeSet::new();
    for function in &program.functions {
        let Type::Named { name, arguments } = &function.return_type else {
            continue;
        };
        let Some(base) = name.strip_suffix("Changes") else {
            continue;
        };
        let Some(owner) = entities.iter().find(|e| e.name == base) else {
            continue;
        };
        let prefix = format!("{}_action_", owner.path);
        let Some(record) = entities.iter().find(|e| e.name == *name) else {
            // A payload-free variant may be a scalar computed field.
            continue;
        };
        if !function.name.starts_with(&prefix) || !hidden.insert(name.as_str()) {
            continue;
        }
        let error = |reason: &str| {
            vec![shape_error(
                format!("invalid action result `{name}`: {reason}"),
                function.name_span,
                HELP,
            )]
        };
        if !arguments.is_empty()
            || record.fields.is_empty()
            || program
                .types
                .iter()
                .any(|d| d.name == *name && !d.invariants().is_empty())
            || record.fields.iter().any(|field| {
                !owner.fields.iter().any(|target| {
                    target.name == field.name
                        && target.ty == field.ty
                        && target.reference == field.reference
                })
            })
        {
            return Err(error("expected a nonempty subset of stored fields"));
        }
        let alias = record.name.to_ascii_lowercase();
        if program.functions.iter().any(|other| {
            other.name == record.path
                || other.name == alias
                || (other.return_type == function.return_type && !other.name.starts_with(&prefix))
        }) {
            return Err(error(
                "the changes record must be exclusive to its owner's actions",
            ));
        }
        super::views::isolated(program, entities, enums, record)
            .map_err(|_| error("another declaration depends on the changes route"))?;
    }
    Ok(hidden)
}
