//! Resolve presentation ownership before removing presentation records. Otherwise
//! e.g. task_view_can_read could silently become a computed field on Task.
use super::{
    default_policy_kind, kind, owning_entity, shape_error, Entity, Kind, Presentation, Program,
    Type,
};
use crate::diagnostic::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};

const VIEW_HELP: &str = "use a pure <entity>_view function returning a direct <RecordName>View literal with title: string and optional subtitle: string, badge: string, highlight: bool; keep that record separate from stored entities and policies";

const SUMMARY_HELP: &str = "use a pure <entity>_summary function returning a direct <RecordName>Summary literal with title: string, value: i64 and optional detail: string, highlight: bool; keep that record separate from stored entities and policies";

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
    changes: &BTreeSet<&str>,
) -> Result<BTreeMap<&'p str, Presentation>, Vec<Diagnostic>> {
    let mut presentations = BTreeMap::new();
    let mut hidden = BTreeSet::new();
    let mut forms = BTreeMap::new();
    let mut tables = BTreeMap::new();
    let mut defaults = BTreeMap::new();
    let mut controls = BTreeMap::new();
    let mut hints = BTreeMap::new();
    let mut rule_messages = BTreeMap::new();
    let mut uploads = BTreeMap::new();
    let mut live = BTreeMap::new();
    for function in &program.functions {
        let (role, suffix, record_suffix, help) = if function.name.ends_with("_view") {
            (Presentation::View, "_view", "View", VIEW_HELP)
        } else if function.name.ends_with("_form") {
            (Presentation::Form, "_form", "Form", super::forms::HELP)
        } else if function.name.ends_with("_table") {
            (
                Presentation::Table,
                "_table",
                "Table",
                super::forms::TABLE_HELP,
            )
        } else if function.name.ends_with("_defaults") {
            (
                Presentation::Defaults,
                "_defaults",
                "Defaults",
                super::defaults::HELP,
            )
        } else if function.name.ends_with("_controls") {
            (
                Presentation::Controls,
                "_controls",
                "Controls",
                super::forms::CONTROLS_HELP,
            )
        } else if function.name.ends_with("_hints") {
            (
                Presentation::Hints,
                "_hints",
                "Hints",
                super::forms::HINTS_HELP,
            )
        } else if function.name.ends_with("_errors") {
            (
                Presentation::Errors,
                "_errors",
                "Errors",
                super::forms::ERRORS_HELP,
            )
        } else if function.name.ends_with("_summary") {
            (Presentation::Summary, "_summary", "Summary", SUMMARY_HELP)
        } else if function.name.ends_with("_uploads") {
            (
                Presentation::Uploads,
                "_uploads",
                "Uploads",
                super::uploads::HELP,
            )
        } else if function.name.ends_with("_live") {
            (Presentation::Live, "_live", "Live", super::live::HELP)
        } else {
            continue;
        };
        let path = &function.name[..function.name.len() - suffix.len()];
        let Type::Named { name, arguments } = &function.return_type else {
            continue;
        };
        // A partial action verb may also end in a presentation suffix.
        if changes.contains(name.as_str()) {
            continue;
        }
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
                format!("invalid {} `{}`: {reason}", role.label(), function.name),
                function.name_span,
                help,
            )]
        };
        let mut owners = entities.iter().filter(|e| prefix(e, path));
        let Some(owner) = owners.next() else {
            return Err(error("no matching entity"));
        };
        let locked =
            role == Presentation::Defaults && *name == format!("{}LockedDefaults", owner.name);
        if owners.next().is_some()
            || owner.path != path
            || default_policy_kind(&function.name).is_some()
            || (!locked && *name != format!("{}{record_suffix}", owner.name))
            || !arguments.is_empty()
            || owner.fields.iter().any(|field| field.name == role.label())
        {
            return Err(error("ambiguous entity, field or result type"));
        }
        if !function.requires.is_empty()
            || !function.ensures.is_empty()
            || function.yields.is_some()
            || function.follows.is_some()
        {
            return Err(error(
                "presentation functions cannot carry contracts or protocols",
            ));
        }
        if (matches!(role, Presentation::Summary | Presentation::View)
            && !record.fields.iter().any(|field| field.name == "title"))
            || (role == Presentation::Summary
                && !record.fields.iter().any(|field| field.name == "value"))
            || (role != Presentation::Defaults
                && record
                    .fields
                    .iter()
                    .any(|field| role.field_type(&field.name).as_ref() != Some(&field.ty)))
            || program
                .types
                .iter()
                .any(|d| d.name == *name && !d.invariants().is_empty())
        {
            return Err(error("invalid presentation fields or record invariant"));
        }

        isolated(program, entities, enums, record).map_err(error)?;
        if program.functions.iter().any(|other| {
            other.name != function.name
                && other
                    .name
                    .strip_suffix(suffix)
                    .is_some_and(|n| prefix(owner, n))
        }) {
            return Err(error("a second convention shadows the presentation record"));
        }
        if role == Presentation::Defaults {
            let fields = super::defaults::project(function, owner, record, locked)?;
            let locked_fields = locked.then(|| {
                record
                    .fields
                    .iter()
                    .map(|f| f.name.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            });
            defaults.insert(owner.path.clone(), (fields, locked_fields));
        }
        if role == Presentation::Uploads {
            uploads.insert(owner.path.clone(), super::uploads::bounds(function, owner)?);
        }
        if role == Presentation::Live {
            live.insert(owner.path.clone(), super::live::events(function)?);
        }
        let options = match role {
            Presentation::Controls => Some(&mut controls),
            Presentation::Hints => Some(&mut hints),
            Presentation::Errors => Some(&mut rule_messages),
            _ => None,
        };
        if let Some(options) = options {
            options.insert(
                owner.path.clone(),
                super::forms::field_options(function, owner, record, role, help)?,
            );
        }
        if matches!(role, Presentation::Form | Presentation::Table) {
            let labels = super::forms::project(function, owner, record, role)?;
            if role == Presentation::Table {
                tables.insert(owner.path.clone(), labels);
            } else {
                forms.insert(owner.path.clone(), labels);
            }
        }
        hidden.insert(name.as_str());
        presentations.insert(function.name.as_str(), role);
    }
    entities.retain_mut(|e| {
        if let Some((fields, locked)) = defaults.remove(&e.path) {
            e.defaults = fields;
            if let Some(names) = locked {
                e.summary.push(format!("locked({names})"));
            }
        }
        if let Some(bounds) = uploads.remove(&e.path) {
            for field in &mut e.fields {
                if let Some(bound) = bounds.get(&field.name) {
                    field.ty = super::Ty::Upload(*bound);
                }
            }
        }
        if let Some(events) = live.remove(&e.path) {
            e.live = Some(events);
            e.summary.push(format!("live({events})"));
        }
        if let Some(fields) = controls.remove(&e.path) {
            e.controls = fields;
        }
        if let Some(fields) = hints.remove(&e.path) {
            e.hints = fields;
        }
        if let Some(fields) = rule_messages.remove(&e.path) {
            e.rule_messages = fields;
        }
        if let Some(fields) = forms.remove(&e.path) {
            e.form = fields;
        }
        if let Some(fields) = tables.remove(&e.path) {
            e.table = fields;
        }
        !hidden.contains(e.name.as_str()) && !changes.contains(e.name.as_str())
    });
    Ok(presentations)
}

// Check against the original route inventory before removing any records.
// Changes records and presentation records obey the same isolation rules.
pub(super) fn isolated(
    program: &Program,
    entities: &[Entity],
    enums: &BTreeMap<String, Vec<String>>,
    record: &Entity,
) -> Result<(), &'static str> {
    let alias = record.name.to_ascii_lowercase();
    if entities.iter().any(|e| {
        (e.name != record.name && (prefix(e, &record.path) || prefix(e, &alias)))
            || e.fields
                .iter()
                .any(|f| f.reference.as_ref() == Some(&record.path))
    }) {
        return Err("a stored entity names or references the presentation record");
    }
    for other in &program.functions {
        if names(&record.path, &other.name) || names(&alias, &other.name) {
            return Err("a second convention shadows the presentation record");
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
                return Err("a parameter refers to a presentation route");
            }
        }
    }
    Ok(())
}

#[derive(Clone, Default)]
pub(super) struct WindowFields {
    pub(super) columns: BTreeSet<String>,
    pub(super) workflows: BTreeSet<String>,
}

// Bind both directions before client selection removes modules. Keep the same table
// and first three board tags as runtime.js, without parsing emitted JS.
pub(super) fn bind_reference_labels(entities: &mut [Entity], windows: Vec<WindowFields>) {
    let targets: BTreeMap<_, _> = entities
        .iter()
        .enumerate()
        .map(|(index, e)| {
            (
                e.path.clone(),
                (index, !e.fields.iter().any(|f| f.ty == super::Ty::Str)),
            )
        })
        .collect();
    let mut incoming: Vec<Vec<_>> = entities.iter().map(|_| Vec::new()).collect();
    for (entity, window) in entities.iter_mut().zip(windows) {
        let mut shown = window.columns;
        let all = shown.is_empty();
        if !all && entity.view.is_none() {
            for step in window.workflows {
                for f in entity
                    .fields
                    .iter()
                    .filter(|f| {
                        f.name != step
                            && (f.reference.is_some() || matches!(f.ty, super::Ty::Enum(_)))
                    })
                    .take(3)
                {
                    shown.insert(f.name.clone());
                }
            }
        }
        for f in &entity.fields {
            if let Some(target) = &f.reference {
                // Unlike window labels, links include every stored reference in schema order.
                incoming[targets[target].0].push(super::IncomingLink {
                    entity: entity.path.clone(),
                    field: f.name.clone(),
                    id_label: targets[&entity.path].1,
                });
                if all || shown.contains(&f.name) {
                    entity.window_labels.push(super::WindowLabel {
                        field: f.name.clone(),
                        target: target.clone(),
                        id_label: targets[target].1,
                    });
                }
            }
        }
        entity
            .window_labels
            .sort_by_key(|item| targets[&item.target].0);
    }
    for (entity, groups) in entities.iter_mut().zip(incoming) {
        entity.incoming = groups;
    }
}
