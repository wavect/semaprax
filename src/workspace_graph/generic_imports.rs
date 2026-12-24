//! Imports of generic declarations in the Workspace and Project graphs.
//!
//! Workspace Semantic Graph v1 states `no_generic_cross_file_composition`. That
//! is true of a graph without such an import, which keeps its schema and bytes.
//! A graph with one selects a later schema: it names the imported declarations
//! and says what stays excluded, also for owned and borrowed values.

use super::{agent_execution, indexed_rust, session_protocol_decl};
use super::{push_json_string, WorkspaceEdge, WorkspaceGraphProjection, WorkspaceResolvedModule};
use std::collections::BTreeSet;

pub(super) const SCHEMA: &str = "semaprax.workspace-semantic-graph.v7";
pub(super) const PROJECT_SCHEMA: &str = "semaprax.project-semantic-graph.v8";

/// What the admitted imports of generic declarations do not include.
pub(crate) const GENERIC: [&str; 4] = [
    "no_imported_generic_function_that_calls_a_function_declared_or_imported_by_its_module",
    "no_imported_generic_function_outside_the_self_contained_scalar_form_except_checked_library_wrappers",
    "no_imported_generic_type_except_admitted_flat_records",
    "no_owned_generic_instance_in_web_exports",
];
/// What the admitted imports of owned and borrowed values do not include.
pub(crate) const OWNERSHIP: [&str; 3] = [
    "no_imported_interface_or_resource_except_the_compiler_owned_stdin_reader",
    "no_imported_owned_or_borrowed_signature_outside_the_admitted_text_bytes_collection_and_closed_value_forms",
    "no_imported_function_that_returns_a_borrowed_view",
];

static NONCLAIMS: [&str; 23] = replace(&super::NONCLAIMS, 6, 7);
static PROJECT_NONCLAIMS: [&str; 15] = replace(&super::PROJECT_GRAPH_NONCLAIMS, 4, 4);

/// `list` with the entry at `generic` replaced by [`GENERIC`] and the entry at
/// `ownership` replaced by [`OWNERSHIP`]. One entry can be both.
pub(crate) const fn replace<const N: usize, const M: usize>(
    list: &[&'static str; N],
    generic: usize,
    ownership: usize,
) -> [&'static str; M] {
    let mut output = [""; M];
    let mut used = 0;
    let mut index = 0;
    while index < N {
        let mut added = 0;
        while index == generic && added < GENERIC.len() {
            output[used] = GENERIC[added];
            used += 1;
            added += 1;
        }
        added = 0;
        while index == ownership && added < OWNERSHIP.len() {
            output[used] = OWNERSHIP[added];
            used += 1;
            added += 1;
        }
        if index != generic && index != ownership {
            output[used] = list[index];
            used += 1;
        }
        index += 1;
    }
    assert!(used == M);
    output
}

/// The identities of the generic functions and types that the modules declare.
pub(super) fn declared(modules: &[WorkspaceResolvedModule]) -> BTreeSet<String> {
    let functions = modules
        .iter()
        .flat_map(|module| module.function_templates.iter())
        .map(|template| template.id.as_str().to_owned());
    let types = modules
        .iter()
        .flat_map(|module| module.types.iter())
        .filter(|ty| !ty.type_parameters.is_empty())
        .map(|ty| ty.id.as_str().to_owned());
    functions.chain(types).collect()
}

/// The generic declarations that the edges import, in identity order.
pub(super) fn imported(declared: &BTreeSet<String>, edges: &[WorkspaceEdge]) -> Vec<String> {
    edges
        .iter()
        .filter(|edge| is_import(edge) && declared.contains(edge.target.as_str()))
        .map(|edge| edge.target.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn is_import(edge: &WorkspaceEdge) -> bool {
    matches!(edge.kind, "function_import" | "type_import")
}

/// Whether the closure of the module at `entry_path` imports a generic
/// declaration.
pub(super) fn reached(
    declared: &BTreeSet<String>,
    edges: &[WorkspaceEdge],
    entry_path: &str,
) -> bool {
    let mut paths = BTreeSet::from([entry_path]);
    let mut pending = vec![entry_path];
    while let Some(path) = pending.pop() {
        for edge in edges
            .iter()
            .filter(|edge| is_import(edge) && edge.caller_path == path)
        {
            if declared.contains(edge.target.as_str()) {
                return true;
            }
            if paths.insert(edge.target_path.as_str()) {
                pending.push(edge.target_path.as_str());
            }
        }
    }
    false
}

/// The schema that the other features of this workspace graph select.
fn base_schema(projection: &WorkspaceGraphProjection) -> &'static str {
    let has = |tag: &str| {
        let mut facts = projection
            .modules
            .iter()
            .flat_map(|module| &module.session_protocol_facts);
        facts.any(|fact| fact.starts_with(tag))
    };
    let base = if has("{\"function\":") {
        session_protocol_decl::SCHEMA_V3
    } else if has("{\"stable_id\":") {
        session_protocol_decl::SCHEMA_V2
    } else {
        super::WORKSPACE_GRAPH_SCHEMA
    };
    indexed_rust::schema(
        agent_execution::schema(base, &projection.modules),
        &projection.modules,
        false,
    )
}

pub(super) fn workspace_schema(projection: &WorkspaceGraphProjection) -> &'static str {
    if projection.generic_imports.is_empty() {
        base_schema(projection)
    } else {
        SCHEMA
    }
}

pub(super) fn workspace_nonclaims(schema: &str) -> &'static [&'static str] {
    if schema == SCHEMA {
        &NONCLAIMS
    } else {
        &super::NONCLAIMS
    }
}

pub(super) fn project_nonclaims(projection: &WorkspaceGraphProjection) -> &'static [&'static str] {
    if projection.generic_imports.is_empty() {
        &super::PROJECT_GRAPH_NONCLAIMS
    } else {
        &PROJECT_NONCLAIMS
    }
}

pub(super) fn append_workspace(
    output: &mut crate::bounded_output::CappedString,
    projection: &WorkspaceGraphProjection,
) {
    append(output, projection, base_schema(projection));
}

pub(super) fn append(
    output: &mut crate::bounded_output::CappedString,
    projection: &WorkspaceGraphProjection,
    base_schema: &str,
) {
    if projection.generic_imports.is_empty() {
        return;
    }
    output.push_str(",\"generic_imports\":{\"base_schema\":");
    push_json_string(output, base_schema);
    output.push_str(",\"authority\":\"none\",\"declarations\":[");
    for (index, id) in projection.generic_imports.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        push_json_string(output, id);
    }
    output.push_str("]}");
}

#[cfg(test)]
#[path = "generic_imports/tests.rs"]
mod tests;
