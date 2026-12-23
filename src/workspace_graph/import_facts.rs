//! Imports of generic declarations and of owned or borrowed values in the
//! Workspace and Project graphs.
//!
//! Two nonclaims of Workspace Semantic Graph v1, one on generic and one on
//! ownership composition between files, are true of a graph without such an
//! import, which keeps its schema and bytes. A graph with one selects a later
//! schema: it names the imported declarations and says what stays excluded.

use super::WorkspaceResolvedModule;
use super::{agent_execution, indexed_rust, session_protocol_decl};
use super::{hir, push_json_string, WorkspaceEdge, WorkspaceGraphProjection};
use crate::hir::{OwnershipMode, ResolvedType, ResolvedTypeDeclarationKind};
use crate::prelude::{OPTION_ID, RESULT_ID};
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

/// The declarations of all modules whose import a v1 nonclaim denies.
pub(super) struct Declared {
    generic: BTreeSet<String>,
    ownership: BTreeSet<String>,
}

/// The same for the imports of a graph, in identity order.
pub(super) struct Imported {
    generic: Vec<String>,
    ownership: Vec<String>,
}

impl Imported {
    pub(super) fn is_empty(&self) -> bool {
        self.generic.is_empty() && self.ownership.is_empty()
    }
}

pub(super) fn declared(modules: &[WorkspaceResolvedModule]) -> Declared {
    let types = || modules.iter().flat_map(|module| module.types.iter());
    let templates = || {
        modules
            .iter()
            .flat_map(|module| module.function_templates.iter())
    };
    let generic = templates()
        .map(|template| template.id.as_str().to_owned())
        .chain(
            types()
                .filter(|ty| !ty.type_parameters.is_empty())
                .map(|ty| ty.id.as_str().to_owned()),
        )
        .collect();

    let authored = types().map(|ty| ty.id.as_str()).collect::<BTreeSet<_>>();
    let mut owners = BTreeSet::new();
    loop {
        let found = types()
            .filter(|ty| !owners.contains(ty.id.as_str()))
            .filter(|ty| declaration_owns(&ty.kind, &authored, &owners))
            .map(|ty| ty.id.as_str())
            .collect::<Vec<_>>();
        if found.is_empty() {
            break;
        }
        owners.extend(found);
    }
    let passes = |params: &[hir::ResolvedParam], result: &ResolvedType| {
        owns(result, &authored, &owners)
            || params.iter().any(|param| {
                param.ownership != OwnershipMode::Value || owns(&param.ty, &authored, &owners)
            })
    };
    let functions = modules
        .iter()
        .flat_map(|module| module.functions.iter())
        .filter(|function| passes(&function.params, &function.return_type))
        .map(|function| function.id.as_str());
    let generic_functions = templates()
        .filter(|template| passes(&template.params, &template.return_type))
        .map(|template| template.id.as_str());
    let ownership = functions
        .chain(generic_functions)
        .chain(owners.iter().copied())
        .map(str::to_owned)
        .collect();
    Declared { generic, ownership }
}

fn declaration_owns(
    kind: &ResolvedTypeDeclarationKind,
    authored: &BTreeSet<&str>,
    owners: &BTreeSet<&str>,
) -> bool {
    match kind {
        ResolvedTypeDeclarationKind::Resource { .. } => true,
        ResolvedTypeDeclarationKind::Record { fields }
        | ResolvedTypeDeclarationKind::Class { fields, .. } => {
            fields.iter().any(|field| owns(&field.ty, authored, owners))
        }
        ResolvedTypeDeclarationKind::Variant { cases } => cases
            .iter()
            .flat_map(|case| &case.fields)
            .any(|field| owns(&field.ty, authored, owners)),
    }
}

/// Whether a value of this type has an owner or is a view of one. `owners` are
/// the authored types already known to have one.
fn owns(ty: &ResolvedType, authored: &BTreeSet<&str>, owners: &BTreeSet<&str>) -> bool {
    match ty {
        ResolvedType::Never
        | ResolvedType::Unit
        | ResolvedType::I64
        | ResolvedType::I32
        | ResolvedType::Char
        | ResolvedType::U8
        | ResolvedType::Usize
        | ResolvedType::ArrayU8(_)
        | ResolvedType::F32
        | ResolvedType::F64
        | ResolvedType::Bool
        | ResolvedType::Function { .. }
        | ResolvedType::TypeParameter { .. } => false,
        ResolvedType::OnceFunction
        | ResolvedType::OnceFunctionI64
        | ResolvedType::OnceFunctionI64Pair
        | ResolvedType::MutFunctionI64
        | ResolvedType::String
        | ResolvedType::Bytes
        | ResolvedType::Str
        | ResolvedType::SliceU8
        | ResolvedType::StringMap => true,
        ResolvedType::Nominal {
            declaration,
            arguments,
        } => {
            let id = declaration.as_str();
            // Of the types that the compiler declares, only the two outcomes
            // are Copy, and only with Copy arguments.
            owners.contains(id)
                || (!authored.contains(id) && id != OPTION_ID && id != RESULT_ID)
                || arguments.iter().any(|ty| owns(ty, authored, owners))
        }
    }
}

pub(super) fn imported(declared: &Declared, edges: &[WorkspaceEdge]) -> Imported {
    let select = |ids: &BTreeSet<String>| {
        edges
            .iter()
            .filter(|edge| is_import(edge) && ids.contains(edge.target.as_str()))
            .map(|edge| edge.target.as_str())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(str::to_owned)
            .collect()
    };
    Imported {
        generic: select(&declared.generic),
        ownership: select(&declared.ownership),
    }
}

fn is_import(edge: &WorkspaceEdge) -> bool {
    matches!(edge.kind, "function_import" | "type_import")
}

/// Whether the closure of the module at `entry_path` has such an import.
pub(super) fn reached(declared: &Declared, edges: &[WorkspaceEdge], entry_path: &str) -> bool {
    let mut paths = BTreeSet::from([entry_path]);
    let mut pending = vec![entry_path];
    while let Some(path) = pending.pop() {
        for edge in edges
            .iter()
            .filter(|edge| is_import(edge) && edge.caller_path == path)
        {
            let target = edge.target.as_str();
            if declared.generic.contains(target) || declared.ownership.contains(target) {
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
    if projection.import_facts.is_empty() {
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
    if projection.import_facts.is_empty() {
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
    if projection.import_facts.is_empty() {
        return;
    }
    output.push_str(",\"import_facts\":{\"base_schema\":");
    push_json_string(output, base_schema);
    output.push_str(",\"authority\":\"none\"");
    for (name, ids) in [
        (",\"generic\":[", &projection.import_facts.generic),
        (",\"ownership\":[", &projection.import_facts.ownership),
    ] {
        output.push_str(name);
        for (index, id) in ids.iter().enumerate() {
            if index > 0 {
                output.push(',');
            }
            push_json_string(output, id);
        }
        output.push(']');
    }
    output.push('}');
}

#[cfg(test)]
#[path = "import_facts/tests.rs"]
mod tests;
