//! Bridge a locked scalar entry to the single-module proof and replay tools.
use super::{
    imported, join, parse, spellings, targets, ProjectProfile, Refusal, SemanticWorkspaceSource,
};
use crate::diagnostic::Diagnostic;
use crate::digest_hex::sha256_hex;
use crate::project::{
    authority::HeldFile, verify_project_lock, with_authenticated_project, ProjectSnapshot,
    MAX_PROJECT_LOCK_BYTES, PROJECT_LOCK_FILE,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

fn unsupported() -> Refusal {
    vec![Diagnostic::io("SPX-G174","locked contract verification requires an equivalent pure scalar entry with explicit function identities")]
}

// The standalone compiler includes unused Option and Result declarations
// that the scalar linker prunes. Both graphs bind the same compiler prelude.
// Disambiguating an import can change a function's display name, never
// its identity. Compare all call targets, contracts and operations in order.
fn comparable(program: &crate::hir::ResolvedProgram, revision: &str) -> Result<Value, Refusal> {
    let graph = crate::graph::to_hir_json(program, revision).map_err(|e| vec![e])?;
    let mut value: Value = serde_json::from_str(&graph).map_err(|_| unsupported())?;
    let nodes = value["nodes"].as_array_mut().ok_or_else(unsupported)?;
    nodes.retain(|node| {
        !(node["identity_origin"] == "compiler_owned"
            && matches!(
                node["id"].as_str(),
                Some(
                    "core.option"
                        | "core.option.none"
                        | "core.option.some"
                        | "core.option.some.value"
                        | "core.result"
                        | "core.result.ok"
                        | "core.result.ok.value"
                        | "core.result.err"
                        | "core.result.err.error"
                )
            ))
    });
    for node in nodes.iter_mut() {
        if node["kind"] != "function"
            || node["identity_origin"] != "explicit"
            || node["persistent"] != true
        {
            return Err(unsupported());
        }
        node["name"] = Value::Null;
    }
    nodes.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    Ok(value)
}

fn project_source(snapshot: &ProjectSnapshot) -> Result<(String, Value), Refusal> {
    let entry = snapshot.entry_program();
    let manifest = snapshot.manifest();
    if manifest.project_profile() != ProjectProfile::ScalarV1
        || !entry.permits.is_empty()
        || !entry.interfaces.is_empty()
        || !entry.agents.is_empty()
        || !entry.function_instances.is_empty()
        || !entry.function_templates.is_empty()
    {
        return Err(unsupported());
    }
    let ids: BTreeSet<_> = entry.functions.iter().map(|f| f.id.as_str()).collect();
    let files: Vec<_> = snapshot
        .sources()
        .iter()
        .map(|s| SemanticWorkspaceSource::new(s.path().to_owned(), s.source().to_owned()))
        .collect();
    let (own, dependencies): (Vec<_>, Vec<_>) = files
        .iter()
        .partition(|s| manifest.sources().contains(&s.path));
    let dependencies = imported(&own, dependencies).map_err(|_| unsupported())?;
    let (modules, layout) = parse(manifest, own, dependencies).map_err(|_| unsupported())?;
    let (names, _) = spellings(&modules, &targets(&modules), &layout.text);
    let mut selected = Vec::new();
    let mut used = vec![None; modules.len()];
    let mut declarations = Vec::new();
    for (i, module) in modules.iter().enumerate() {
        let mut functions = BTreeSet::new();
        for f in &module.program.functions {
            if ids.contains(f.stable_id.as_str()) {
                functions.insert(f.name.clone());
                declarations.push(json!({"id":f.stable_id,"module":module.program.module,"path":layout.parts[i].path,"name":f.name}));
            }
        }
        if !functions.is_empty() {
            if module.own {
                selected.push(i);
            } else {
                used[i] = Some(functions);
            }
        }
    }
    if selected.first() != Some(&0) || declarations.len() != ids.len() {
        return Err(unsupported());
    }
    let joined = join(&modules, &names, &selected, &used, vec![]);
    let source = crate::format::canonical(&joined);
    let checked = crate::check(&source, "snapshot.spx")?;
    let projection = crate::hir::resolve(&checked)?;
    let revision = crate::graph::revision(&checked);
    if comparable(entry, &revision)? != comparable(&projection, &revision)? {
        return Err(unsupported());
    }
    Ok((source, Value::Array(declarations)))
}

/// Run a read-only operation over the exact scalar entry used for proof.
/// Discard its result on lock or project drift, including dependency subjects.
pub fn with_locked_contract_source<T>(
    manifest: &Path,
    operation: impl FnOnce(&str, &Value) -> T,
) -> Result<T, Refusal> {
    with_authenticated_project(manifest, |snapshot| {
        snapshot.check()?;
        let mut lock = HeldFile::open(
            snapshot.root().join(PROJECT_LOCK_FILE),
            MAX_PROJECT_LOCK_BYTES,
        )?;
        let verified = verify_project_lock(snapshot, &lock.utf8()?)?;
        let (source, declarations) = project_source(snapshot)?;
        let binding = json!({
            "scope":"scalar_entry","entry":snapshot.entry_program().entrypoint.as_str(),
            "name":snapshot.manifest().name(),"version":snapshot.manifest().package_version(),
            "lock":verified.digest(),"revision":verified.program_root(),
            "manifest":snapshot.held_manifest.input_digest(),
            "workspace_graph":snapshot.revision.semantic_graph_digest(),
            "interface":snapshot.scalar_wit_interface_v1()?.wit_digest(),
            "dependency_inputs":snapshot.held_dependency_sources.iter().map(HeldFile::input_digest).collect::<Vec<_>>(),
            "declarations":declarations,"projection":format!("sha256:{}",sha256_hex(source.as_bytes())),
        });
        lock.recheck()?;
        snapshot.recheck()?;
        let result = operation(&source, &binding);
        lock.recheck()?;
        Ok(result)
    })
}
