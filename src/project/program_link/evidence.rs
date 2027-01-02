//! Replayable evidence for the joined linker. The scalar image and its
//! handles have a separate contract and are never synthesized here.
use super::handoff::with_linked;
use super::{inventory, with_held_program, Inputs, ProjectProgram, Refusal};
use crate::diagnostic::Diagnostic;
use crate::digest_hex::{framed_values_digest, payload_digest, sha256_hex};
use crate::hir::{self, ResolvedProgram};
use crate::project::{
    external_dependencies, ImageFacetOptions, ProjectSnapshot, MAX_PROJECT_LOCK_BYTES,
    PROJECT_LOCK_FILE,
};
use serde_json::{json, Value};
use std::path::Path;

const LOCK: &str = "semaprax.program-lock.v1";
const INSTANCES: &str = "semaprax.program-instances.v2";

fn error(code: &'static str, message: &'static str) -> Refusal {
    vec![Diagnostic::io(code, message)]
}

struct Evidence {
    entry: ResolvedProgram,
    digest: String,
    lock: String,
}

fn closure(program: &ResolvedProgram, revision: &str) -> Result<Value, Refusal> {
    // Includes concrete substitutions, direct function references, effect
    // declarations, contracts and cleanup plans. No host paths enter the hash.
    let graph = crate::graph::to_hir_json(program, revision).map_err(|e| vec![e])?;
    Ok(json!({
        "revision":revision, "graph_digest":payload_digest(b"semaprax.program-lock.graph.v1\0",graph.as_bytes()),
        "permits":program.permits,"instance_count":program.function_instances.len(),
    }))
}

impl Evidence {
    fn build(
        held: &mut ProjectSnapshot<Inputs>,
        project: &ProjectProgram,
    ) -> Result<Self, Refusal> {
        let inputs = &held.revision;
        let manifest = &inputs.manifest;
        let entry = hir::resolve(project.program())?;
        let mut subjects = Vec::new();
        let pins = external_dependencies::pin::required(manifest);
        let count = manifest.dependency_sources().len();
        if held.held_dependency_sources.len() != count + pins.len() {
            return Err(error("SPX-J102", "joined program input inventory changed"));
        }
        let (files, pin_files) = held.held_dependency_sources.split_at_mut(count);
        if held.installed.len() != count {
            return Err(error(
                "SPX-J102",
                "joined program subject inventory changed",
            ));
        }
        for ((row, file), verified) in manifest
            .dependency_sources()
            .iter()
            .zip(files)
            .zip(&held.installed)
        {
            if verified.coordinate.package != row.name() {
                return Err(error("SPX-J102", "joined program subject order changed"));
            }
            file.recheck()?;
            subjects.push(json!({
                "name": verified.coordinate.package, "version":verified.coordinate.version,
                "path":row.path(), "file_digest":file.input_digest(), "subject_digest":verified.subject_digest,
            }));
        }
        let pins: Vec<_> = pins.into_iter().zip(pin_files).map(|((path,target),file)|
            json!({"path":path,"target":target,"file_digest":file.input_digest()})).collect();
        let sources: Vec<_> = inputs.sources.iter().map(|source| json!({
            "path":source.path, "digest":format!("sha256:{}",sha256_hex(source.source.as_bytes()))
        })).collect();
        let payload = json!({
            "schema":LOCK,"compiler":env!("CARGO_PKG_VERSION"),"name":manifest.name(),
            "version":manifest.package_version(),"manifest_digest":held.held_manifest.input_digest(),
            "sources":sources,"subjects":subjects,"policy_pins":pins,"capabilities":manifest.capabilities(),
            "entry":closure(&entry, &crate::graph::revision(project.program()))?,
            "entrypoint":entry.entrypoint.as_str(),"web_exports":manifest.web_exports(),
            "whole":closure(project.whole(),project.revision())?,
            "test_module":project.test_module(),"test_main":project.test_main(),
            "cases": project.case_functions().map(|f| f.stable_id.as_str()).collect::<Vec<_>>(),
            "laws": project.law_functions().map(|f| f.stable_id.as_str()).collect::<Vec<_>>(),
        }).to_string();
        let digest = payload_digest(b"semaprax.program-lock.v1\0", payload.as_bytes());
        let lock = format!("{{\"bytes\":{},\"digest\":\"{digest}\",\"payload\":{payload},\"schema\":\"{LOCK}\"}}\n",payload.len());
        if lock.len() > MAX_PROJECT_LOCK_BYTES {
            return Err(error(
                "SPX-J124",
                "joined program lock exceeds its byte limit",
            ));
        }
        Ok(Self {
            entry,
            digest,
            lock,
        })
    }
}

/// Run `scalar` on the ordinary link. After a refusal of the scalar profile,
/// supply canonical joined bytes and digest from the same held inputs.
/// Publication is explicit and owned by the caller. A drift after publication
/// is uncertain.
pub fn with_program_lock<T>(
    manifest: &Path,
    write: bool,
    scalar: impl FnOnce(&mut ProjectSnapshot) -> Result<T, Refusal>,
    operation: impl FnOnce(&Path, &str, &str, &str) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let joined =
        |held: &mut ProjectSnapshot<Inputs>, project: ProjectProgram| -> Result<T, Refusal> {
            let proof = Evidence::build(held, &project)?;
            let path = held.root.join(PROJECT_LOCK_FILE);
            if write
                && held
                    .declared_inputs
                    .iter()
                    .any(|i| i.canonical_path == path)
            {
                return Err(error(
                    "SPX-J125",
                    "the lock destination is a declared program input",
                ));
            }
            held.recheck()?;
            let result = operation(&path, project.name(), &proof.lock, &proof.digest);
            if write && result.is_ok() {
                held.published_subject = Some("joined program lock");
            }
            result
        };
    with_linked(manifest, scalar, joined, |errors, cause| {
        if cause.is_empty() {
            errors
        } else {
            cause
        }
    })
}

/// Supply only the joined entry to the list checker. Keep test roots in the
/// authenticated lock, outside the proof coverage and callback inventory.
pub fn with_locked_list_law_source<T>(
    manifest: &Path,
    operation: impl FnOnce(&str, &Value) -> T,
) -> Result<T, Refusal> {
    with_held_program(manifest, |held, project| {
        let mut lock = crate::project::authority::HeldFile::open(
            held.root.join(PROJECT_LOCK_FILE),
            MAX_PROJECT_LOCK_BYTES,
        )?;
        let proof = Evidence::build(held, &project)?;
        if lock.utf8()? != proof.lock {
            return Err(error(
                "SPX-J124",
                "list laws require the current joined program lock",
            ));
        }
        let source = crate::format::canonical(project.program());
        let checked = crate::check(&source, "snapshot.spx")?;
        let projected = hir::resolve(&checked)?;
        let revision = crate::graph::revision(&checked);
        if closure(&proof.entry, &revision)? != closure(&projected, &revision)? {
            return Err(error(
                "SPX-G174",
                "list-law projection changed the joined entry",
            ));
        }
        let found = inventory::inventory(&project, &proof.entry)?;
        if found.entry_open {
            return Err(error(
                "SPX-G227",
                "list laws require every entry callback target to be known",
            ));
        }
        let mut rows = found.rows;
        rows.retain(|row| {
            row["entry"] == true
                && matches!(
                    row["template_id"].as_str(),
                    Some("std.list.map" | "std.list.filter")
                )
        });
        for row in &mut rows {
            row["callback_targets"]
                .as_array_mut()
                .ok_or_else(|| error("SPX-G227", "missing callback inventory"))?
                .retain(|target| target["root"] == "entry");
        }
        let binding = json!({
            "scope":"list_law_calls", "name":project.name(), "lock":proof.digest,
            "entry":proof.entry.entrypoint.as_str(),"instances":rows,
            "projection":format!("sha256:{}",sha256_hex(source.as_bytes())),
        });
        lock.recheck()?;
        held.recheck()?;
        let result = operation(&source, &binding);
        lock.recheck()?;
        Ok(result)
    })
    .map_err(|errors| {
        if errors.is_empty() {
            error("SPX-G174", "list laws require a joined program")
        } else {
            errors
        }
    })
}

/// Inspect only the exact, still-held joined lock and its declared subjects.
pub(in crate::project) fn with_locked_packages<T>(
    manifest: &Path,
    operation: impl FnOnce(crate::project::package_inspect::View<'_>) -> Result<T, Vec<Diagnostic>>,
) -> Result<T, Vec<Diagnostic>> {
    with_held_program(manifest, |held, project| {
        let mut lock = crate::project::authority::HeldFile::open(
            held.root.join(PROJECT_LOCK_FILE),
            MAX_PROJECT_LOCK_BYTES,
        )?;
        let proof = Evidence::build(held, &project)?;
        if lock.utf8()? != proof.lock {
            return Err(error(
                "SPX-J124",
                "package inspection requires the current joined program lock",
            ));
        }
        held.recheck()?;
        let inputs = &held.revision;
        let sources = inputs
            .sources
            .iter()
            .map(|s| (s.path.as_str(), s.source.as_str()));
        lock.recheck()?;
        let result = operation(crate::project::package_inspect::View {
            manifest: &inputs.manifest,
            sources: sources.collect(),
            installed: &held.installed,
            lock_digest: &proof.digest,
            inputs: crate::project::package_inspect::input_digests(held, &lock)?,
        });
        lock.recheck()?;
        held.recheck()?;
        result
    })
    .map_err(|errors| {
        if errors.is_empty() {
            error("SPX-G174", "package inspection requires a joined program")
        } else {
            errors
        }
    })
}

/// Run `scalar` on the ordinary link. After a refusal of the scalar profile,
/// inspect the joined program's entry and test roots from the same held inputs.
/// Cursors carry no authority and cannot be reused across templates, page sizes
/// or revisions.
pub fn joined_instances(
    manifest: &Path,
    template: &str,
    required: Option<&str>,
    cursor: Option<&str>,
    options: ImageFacetOptions,
    scalar: impl FnOnce(&mut ProjectSnapshot) -> Result<String, Refusal>,
) -> Result<String, Refusal> {
    let joined = |held: &mut ProjectSnapshot<Inputs>,
                  project: ProjectProgram|
     -> Result<String, Refusal> {
        if template.is_empty() || template.len() > 4096 || cursor.is_some_and(|s| s.len() > 100) {
            return Err(error(
                "SPX-G228",
                "joined instance selector exceeds its bounds",
            ));
        }
        let proof = Evidence::build(held, &project)?;
        let owner = project
            .whole()
            .function_templates
            .iter()
            .find(|f| f.id.as_str() == template)
            .ok_or_else(|| error("SPX-G227", "joined program template is unavailable"))?;
        let part = project.layout.part(owner.span.line);
        let found = inventory::inventory(&project, &proof.entry)?;
        let status = |open: bool| if open { "open" } else { "closed" };
        let mut rows = found.rows;
        rows.retain(|row| row["template_id"] == template);
        if required.is_some_and(|id| {
            !rows
                .iter()
                .any(|row| row["entry"] == true && row["instance_id"] == id)
        }) {
            return Err(error(
                "SPX-G227",
                "required instance is unavailable in this template's entry program",
            ));
        }
        let size = options.page_size();
        let cursor_for = |offset: usize| {
            format!(
                "{}:{}",
                offset,
                framed_values_digest(
                    b"semaprax.program-instances.cursor.v2\0",
                    &[
                        &proof.digest,
                        template,
                        &size.to_string(),
                        &offset.to_string()
                    ]
                )
            )
        };
        let offset = match cursor {
            None => 0,
            Some(c) => c
                .split_once(':')
                .and_then(|(offset, _)| offset.parse::<usize>().ok())
                .filter(|&n| n > 0 && n < rows.len() && n % size == 0 && cursor_for(n) == c)
                .ok_or_else(|| {
                    error("SPX-G229", "joined instance cursor is stale or mismatched")
                })?,
        };
        let end = (offset + size).min(rows.len());
        let report = json!({
            "schema":INSTANCES,"lock_digest":proof.digest,"template_id":template,
            "module":part.module,"path":part.path,"line":owner.span.line-part.lines,
            "offset":offset,"total_instances":rows.len(),"instances":&rows[offset..end],
            "next_cursor":(end<rows.len()).then(||cursor_for(end)),
            "callable_flow":{"entry":status(found.entry_open),"test":status(found.test_open)},
            "unresolved":found.unresolved,
            "source_authority":false,"target_execution":false,
        })
        .to_string();
        if report.len() > options.max_bytes() {
            return Err(error(
                "SPX-G228",
                "joined instance page exceeds its byte bound",
            ));
        }
        Ok(report)
    };
    with_linked(manifest, scalar, joined, |errors, mut cause| {
        // Keep the original portability refusal when a replacement provider
        // also breaks type checking in the joined linker.
        if cause.is_empty() || cause.iter().any(|d| d.code.starts_with("SPX-T")) {
            cause.extend(errors);
        }
        cause
    })
}

#[cfg(test)]
mod tests;
