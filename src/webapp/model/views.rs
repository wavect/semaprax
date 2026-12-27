//! Resolve view ownership before removing presentation records. Otherwise
//! e.g. task_view_can_read could silently become a computed field on Task.
use super::{
    default_policy_kind, kind, owning_entity, shape_error, Entity, Kind, Program, Ty, Type,
};
use crate::diagnostic::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};

const HELP: &str = "use a pure <entity>_view function returning a direct <RecordName>View literal with title: string and optional subtitle: string, badge: string, highlight: bool; keep that record separate from stored entities and policies";

fn prefix(entity: &Entity, name: &str) -> bool {
    name == entity.path || name == entity.name.to_ascii_lowercase()
}

fn names(path: &str, name: &str) -> bool {
    name.strip_prefix(path).is_some_and(|s| s.starts_with('_'))
}

pub(super) fn separate<'p>(
    program: &'p Program,
    entities: &mut Vec<Entity>,
    enums: &BTreeMap<String, Vec<String>>,
) -> Result<BTreeSet<&'p str>, Vec<Diagnostic>> {
    let mut views = BTreeSet::new();
    let mut hidden = BTreeSet::new();
    for function in &program.functions {
        let Some(path) = function.name.strip_suffix("_view") else {
            continue;
        };
        let Type::Named { name, arguments } = &function.return_type else {
            continue;
        };
        // Scalar computed fields, including payload-free enums, keep v1 behavior.
        let Some(record) = entities.iter().find(|e| e.name == *name) else {
            continue;
        };
        // e.g. task_action_reset_view returns Task itself. Its verb ends
        // in _view, but this is not a request to hide the stored record.
        if function
            .name
            .strip_prefix(record.path.as_str())
            .is_some_and(|s| s.starts_with("_action_"))
        {
            continue;
        }
        let error = |reason: &str| {
            vec![shape_error(
                format!("invalid view `{}`: {reason}", function.name),
                function.name_span,
                HELP,
            )]
        };
        let mut owners = entities.iter().filter(|e| prefix(e, path));
        let Some(owner) = owners.next() else {
            return Err(error("no matching entity"));
        };
        if owners.next().is_some()
            || owner.path != path
            || default_policy_kind(&function.name).is_some()
            || *name != format!("{}View", owner.name)
            || !arguments.is_empty()
            || owner.fields.iter().any(|field| field.name == "view")
        {
            return Err(error("ambiguous entity, field or result type"));
        }
        if !function.requires.is_empty()
            || !function.ensures.is_empty()
            || function.yields.is_some()
            || function.follows.is_some()
        {
            return Err(error("view functions cannot carry contracts or protocols"));
        }
        if !record.fields.iter().any(|field| field.name == "title")
            || record.fields.iter().any(|field| {
                !matches!(
                    (field.name.as_str(), &field.ty),
                    ("title" | "subtitle" | "badge", Ty::Str) | ("highlight", Ty::Bool)
                )
            })
            || program
                .types
                .iter()
                .any(|d| d.name == *name && !d.invariants().is_empty())
        {
            return Err(error("invalid presentation fields or record invariant"));
        }

        let alias = record.name.to_ascii_lowercase();
        if entities.iter().any(|e| {
            (e.name != *name && (prefix(e, &record.path) || prefix(e, &alias)))
                || e.fields
                    .iter()
                    .any(|f| f.reference.as_ref() == Some(&record.path))
        }) {
            return Err(error(
                "a stored entity names or references the presentation record",
            ));
        }
        for other in &program.functions {
            if names(&record.path, &other.name)
                || names(&alias, &other.name)
                || (other.name != function.name
                    && other
                        .name
                        .strip_suffix("_view")
                        .is_some_and(|n| prefix(owner, n)))
            {
                return Err(error(
                    "a second view or convention shadows the presentation record",
                ));
            }
            // Pairwise constraints and rollups also use longest-prefix
            // lookup. Do not let removing a route redirect them to a parent.
            for param in &other.params {
                let constraint = param
                    .name
                    .strip_prefix("other_")
                    .is_some_and(|rest| names(&record.path, rest) || names(&alias, rest));
                let rollup = ["count_", "sum_"].iter().any(|p| {
                    param
                        .name
                        .strip_prefix(*p)
                        .is_some_and(|rest| rest == record.path || names(&record.path, rest))
                });
                if !constraint && !rollup {
                    continue;
                }
                let Some((index, length)) = owning_entity(entities, &other.name) else {
                    continue;
                };
                let entity = &entities[index];
                // Direct field binding precedes either convention.
                if entity.fields.iter().any(|field| {
                    field.name == param.name
                        && super::scalar(&param.ty, enums).as_ref() == Some(&field.ty)
                }) {
                    continue;
                }
                let convention = kind(entity, &other.name[length + 1..]);
                if (constraint && convention == Kind::Constraint)
                    || (rollup && convention == Kind::Computed)
                {
                    return Err(error("a parameter refers to a presentation route"));
                }
            }
        }
        hidden.insert(name.as_str());
        views.insert(function.name.as_str());
    }
    entities.retain(|e| !hidden.contains(e.name.as_str()));
    Ok(views)
}
