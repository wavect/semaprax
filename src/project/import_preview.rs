//! An invalid project has no base revision. Bind its exact held inputs instead.
use super::{
    build, grammar, load_snapshot_building, source_hint::unknown_function_name, ProjectHostAccess,
    ProjectManifest, ProjectRevision, MAX_MODULE_BYTES, MAX_STABLE_ID_BYTES,
    MAX_TOTAL_SOURCE_BYTES, PROJECT_SCHEMA,
};
use crate::digest_hex::{framed_values_digest, plain_sha256};
use crate::semantic_workspace::SemanticWorkspaceSource;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

const SCHEMA: &str = "semaprax.project-import-preview.v1";

/// Check one insertion without publishing a revision or returning file authority.
/// Only the buffered report can escape the final recheck of the original files.
pub fn preview_import(path: &Path, expected_inputs: Option<&str>) -> Value {
    load_snapshot_building(path, ProjectHostAccess::Generic, |manifest, sources| {
        prepare(manifest, sources, expected_inputs)
            .ok_or_else(|| grammar("no verified project import"))
    })
    .map(|(_, report)| report)
    .unwrap_or_else(|_| json!({"schema":SCHEMA, "status":"refused"}))
}

fn digest(source: &str) -> String {
    format!("sha256:{:x}", plain_sha256(source.as_bytes()))
}

fn prepare(
    manifest: ProjectManifest,
    mut sources: Vec<SemanticWorkspaceSource>,
    expected_inputs: Option<&str>,
) -> Option<(Arc<ProjectRevision>, Value)> {
    if manifest.manifest_schema() != PROJECT_SCHEMA {
        return None;
    }
    let text = manifest.to_canonical_toml();
    let mut frames = vec![text.as_str()];
    for file in &sources {
        frames.extend([file.path.as_str(), file.source.as_str()]);
    }
    let inputs = framed_values_digest(b"semaprax.project-import-inputs.v1\0", &frames);
    if expected_inputs.is_some_and(|expected| expected != inputs) {
        return None;
    }

    // Work on compiler diagnostics before human hints or sibling discovery.
    let original = sources
        .iter()
        .map(|s| SemanticWorkspaceSource::new(s.path.clone(), s.source.clone()))
        .collect();
    let errors = build::build_owned(&manifest, original).err()?;
    let first = errors.first()?;
    let name = unknown_function_name(first)?;
    let path = first.path.as_deref()?;
    if name == "main"
        || name.len() > MAX_STABLE_ID_BYTES
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || errors
            .iter()
            .any(|e| e.path != first.path || unknown_function_name(e) != Some(name))
    {
        return None;
    }

    let mut provider = None;
    let mut insertion = None;
    for (index, file) in sources.iter().enumerate() {
        let (program, canonical) = crate::parse_canonical(&file.source, &file.path).ok()?;
        if canonical != file.source || !program.permits.is_empty() {
            return None;
        }
        if file.path == path {
            let header = format!("module {};\n", program.module);
            if !file.source.starts_with(&header)
                || program.module_uses.iter().any(|u| u.alias == name)
            {
                return None;
            }
            insertion = Some((index, header.len()));
        }
        for f in &program.functions {
            if !f.effects.is_empty() {
                return None;
            }
            if f.name == name {
                if provider.is_some()
                    || program.module.len() > MAX_MODULE_BYTES
                    || file.path == path
                    || !f.explicit_id
                    || f.stable_id.len() > MAX_STABLE_ID_BYTES
                    || !f
                        .stable_id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                {
                    return None;
                }
                provider = Some((
                    file.path.clone(),
                    program.module.clone(),
                    f.stable_id.clone(),
                ));
            }
        }
    }

    let (owner, module, id) = provider?;
    let (index, start) = insertion?;
    let replacement = format!("use function @id(\"{id}\") from {module} as {name};\n");
    let total: usize = sources.iter().map(|file| file.source.len()).sum();
    if total.checked_add(replacement.len())? > MAX_TOTAL_SOURCE_BYTES {
        return None;
    }
    let source = &mut sources[index].source;
    let before = digest(source);
    source.insert_str(start, &replacement);
    let after = digest(source);
    let built = build::build_owned(&manifest, sources).ok()?;
    let revision = Arc::new(ProjectRevision::from_built(manifest, built));
    revision.check().ok()?;
    let report = json!({
        "schema":SCHEMA, "status":"verified", "inputs":inputs, "manifest":digest(&text),
        "provider":{"path":owner, "module":module, "id":id, "name":name},
        "edit":{"path":path, "start":start, "end":start, "replacement":replacement,
                "before":before, "after":after},
        "revision":revision.project_revision(), "graph":revision.semantic_graph_digest()
    });
    Some((revision, report))
}
