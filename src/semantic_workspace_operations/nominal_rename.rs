//! Source-only reuse of the checked Operations occurrence and replay engine.
//! This private route does not parse or relax the public multi-operation wire.
//!
//! The base of a rename is a complete checked Project. Its facts are read from
//! what the Project retains, so no second graph is built for it.

use super::*;
use workspace_graph::{RetainedOperationFacts, WorkspaceEdge, WorkspaceSource};

/// A rename has the limits of the Project it comes from. The public
/// multi-operation wire keeps its smaller ones.
const MAX_FILES: usize = semantic_workspace::MAX_MANAGED_FILES;
/// The occurrence facts of both sides, the plan and its replay.
pub(crate) const MAX_RENAME_BYTES: usize = 4 * workspace_graph::MAX_BUILDER_BYTES;
const BYTES: &str = "rename_builder_bytes";

/// What a replay compares.
pub(super) struct ReplayFacts<'a> {
    pub(super) declarations: &'a [workspace_graph::WorkspaceGraphChangeDeclaration],
    pub(super) edges: &'a [WorkspaceEdge],
    pub(super) sidecar: &'a workspace_graph::WorkspaceOperationSidecar,
}

impl<'a> ReplayFacts<'a> {
    fn of(facts: &'a RetainedOperationFacts, edges: &'a [WorkspaceEdge]) -> Self {
        Self {
            declarations: &facts.declarations,
            edges,
            sidecar: &facts.sidecar,
        }
    }
}

impl<'a> From<&'a workspace_graph::WorkspaceGraphOperationView> for ReplayFacts<'a> {
    fn from(view: &'a workspace_graph::WorkspaceGraphOperationView) -> Self {
        Self {
            declarations: view.graph.declarations(),
            edges: view.graph.edges(),
            sidecar: &view.sidecar,
        }
    }
}

/// One checked Project: its parsed sources in one order, and what its build
/// retained.
pub(crate) struct NominalRenameSide<'a> {
    pub(crate) programs: Vec<crate::ast::Program>,
    pub(crate) sources: Vec<WorkspaceSource>,
    pub(crate) modules: &'a [workspace_graph::WorkspaceGraphProjectionModule],
    pub(crate) declarations: &'a [workspace_graph::WorkspaceGraphProjectionDeclaration],
    pub(crate) edges: &'a [WorkspaceEdge],
}

pub(crate) fn derive_nominal_rename(
    base: NominalRenameSide<'_>,
    entry_module: &str,
    target: &str,
    name: &str,
) -> Result<Vec<semantic_workspace::SemanticWorkspaceSource>, Vec<Diagnostic>> {
    bounded(target, "target_id_bytes", MAX_TARGET_ID_BYTES, false)?;
    bounded(name, "name_bytes", MAX_NAME_BYTES, true)?;
    if !valid_qualified_module(entry_module) || entry_module.len() > MAX_ENTRY_MODULE_BYTES {
        return Err(binding(false));
    }
    let files = &base.sources;
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(limit("managed_files", MAX_FILES));
    }
    if files
        .iter()
        .any(|source| source.path.len() > MAX_PATH_BYTES)
    {
        return Err(limit("path_bytes", MAX_PATH_BYTES));
    }
    let mut spent = 0;
    let facts = charged(&mut spent, || {
        workspace_graph::retained_operation_facts(
            base.programs,
            files,
            base.modules,
            base.declarations,
        )
    })?;
    let (operations, sources) = charged(&mut spent, || {
        plan(files, &facts, entry_module, target, name)
    })?;
    let mut paths = sources
        .iter()
        .map(|source| source.path.clone())
        .collect::<Vec<_>>();
    paths.sort();
    let path_set = semantic_workspace::render_path_set(&paths)?;
    // The candidate graph is built outside the budget of the plan. Inside it
    // the builder may not repeat an attempt with a tighter layout, which a
    // large Project needs, and each of its bytes would count twice.
    let remaining = MAX_RENAME_BYTES
        .checked_sub(spent)
        .ok_or_else(|| limit(BYTES, MAX_RENAME_BYTES))?;
    let candidate = semantic_workspace::preflight_owned_for_operations(
        &path_set,
        sources,
        workspace_graph::MAX_BUILDER_BYTES,
        remaining,
    )
    .map_err(rename_limit)?;
    let (candidate_files, _, _, candidate_build) = candidate.into_snapshot_parts();
    let candidate_view = candidate_build.into_operation_view()?;
    if !facts.same_modules(candidate_view.graph.modules()) {
        return Err(replay());
    }
    spent = spent.saturating_add(candidate_view.builder_bytes);
    charged(&mut spent, || {
        finish(
            candidate_files,
            ReplayFacts::of(&facts, base.edges),
            &candidate_view,
            &operations,
        )
    })
}

/// Run one step of a rename on what is left of its budget.
fn charged<T>(
    spent: &mut usize,
    step: impl FnOnce() -> Result<T, Vec<Diagnostic>>,
) -> Result<T, Vec<Diagnostic>> {
    let remaining = MAX_RENAME_BYTES
        .checked_sub(*spent)
        .ok_or_else(|| limit(BYTES, MAX_RENAME_BYTES))?;
    let (result, overflowed, used) = crate::bounded_output::with_limit_usage(remaining, step);
    if overflowed {
        return Err(limit(BYTES, MAX_RENAME_BYTES));
    }
    *spent += used;
    result
}

type Plan = (
    [Operation; 1],
    Vec<semantic_workspace::SemanticWorkspaceSource>,
);

fn plan(
    files: &[WorkspaceSource],
    view: &RetainedOperationFacts,
    entry_module: &str,
    target: &str,
    name: &str,
) -> Result<Plan, Vec<Diagnostic>> {
    if !view
        .modules
        .iter()
        .any(|module| module.module == entry_module)
    {
        return Err(binding(false));
    }
    let selected = view
        .sidecar
        .declarations
        .iter()
        .find(|declaration| declaration.explicit && declaration.id == target)
        .ok_or_else(|| binding(false))?;
    let file = files
        .iter()
        .find(|file| file.path == selected.path)
        .ok_or_else(|| binding(false))?;
    // The kind of the sidecar must be the kind of the declaration in the source.
    reserve_operations(
        file.source
            .len()
            .checked_mul(4)
            .ok_or_else(|| limit(BYTES, MAX_RENAME_BYTES))?,
    )?;
    let program = crate::parse(&file.source, Path::new(&file.path)).map_err(|error| vec![error])?;
    let (subject, source_name) = source_subject(&program, target).ok_or_else(|| binding(false))?;
    if selected.kind != subject.text() || selected.name != source_name || selected.name == name {
        return Err(binding(false));
    }
    reserve_operations(
        std::mem::size_of::<Operation>()
            + selected.path.len()
            + target.len()
            + selected.name.len()
            + name.len(),
    )?;
    let operation = Operation::Declaration {
        path: selected.path.clone(),
        subject,
        target_id: target.to_owned(),
        from: selected.name.clone(),
        to: name.to_owned(),
    };
    let operations = [operation];
    validate_candidate_namespaces(&view.sidecar, &operations)?;
    let occurrences = selected_occurrences(&view.sidecar, &operations[0]).ok_or_else(replay)?;
    if occurrences.is_empty() {
        return Err(replay());
    }
    if occurrences.len() > MAX_PLANNED_EDITS {
        return Err(limit("planned_edits", MAX_PLANNED_EDITS));
    }
    reserve_operations(
        occurrences
            .len()
            .checked_mul(
                std::mem::size_of::<PlannedEditFact>()
                    + selected.path.len()
                    + name.len()
                    + std::mem::size_of::<&PlannedEditFact>(),
            )
            .ok_or_else(|| limit(BYTES, MAX_RENAME_BYTES))?,
    )?;
    let mut replacement_bytes = 0usize;
    let mut edits = Vec::with_capacity(occurrences.len());
    for occurrence in occurrences {
        let file = files
            .iter()
            .find(|file| file.path == occurrence.path)
            .ok_or_else(replay)?;
        if file.source.get(occurrence.span.start..occurrence.span.end)
            != Some(selected.name.as_str())
        {
            return Err(replay());
        }
        let replacement = if let Some(binding) = &occurrence.shorthand_binding {
            reserve_operations(binding.len() + 2)?;
            crate::bounded_output::budgeted_format(format_args!("{name}: {binding}"))
        } else {
            name.to_owned()
        };
        replacement_bytes = replacement_bytes
            .checked_add(replacement.len())
            .ok_or_else(|| limit("edit_replacement_bytes", MAX_EDIT_REPLACEMENT_BYTES))?;
        if replacement_bytes > MAX_EDIT_REPLACEMENT_BYTES {
            return Err(limit("edit_replacement_bytes", MAX_EDIT_REPLACEMENT_BYTES));
        }
        reserve_operations(occurrence.path.len())?;
        edits.push(PlannedEditFact {
            path: occurrence.path.clone(),
            start: occurrence.span.start,
            end: occurrence.span.end,
            replacement,
            operation_index: 0,
        });
    }
    edits.sort_by(|left, right| {
        (&left.path, left.start, left.end).cmp(&(&right.path, right.start, right.end))
    });
    reserve_operations(
        files.len() * std::mem::size_of::<semantic_workspace::SemanticWorkspaceSource>(),
    )?;
    let mut sources = Vec::with_capacity(files.len());
    let mut changed_bytes = 0usize;
    for file in files {
        reserve_operations(file.path.len())?;
        let refs = edits
            .iter()
            .filter(|edit| edit.path == file.path)
            .collect::<Vec<_>>();
        let source = if !refs.is_empty() {
            let replacement = render_candidate_source(&file.source, &refs)?;
            validate_replacement_source_per_path(&replacement)?;
            // A renamed label can cease to share its binding's spelling (or
            // acquire it). Canonicalize the explicit source transformation so
            // shorthand remains only a projection, never a binding mutation.
            reserve_operations(
                replacement
                    .len()
                    .checked_mul(4)
                    .ok_or_else(|| limit(BYTES, MAX_RENAME_BYTES))?,
            )?;
            let (parsed, comments) =
                crate::parse_with_comments(&replacement, Path::new(&file.path))
                    .map_err(|error| vec![error])?;
            let replacement = crate::format::comments::canonical_with_comments(&parsed, &comments);
            validate_replacement_source_per_path(&replacement)?;
            changed_bytes = changed_bytes
                .checked_add(replacement.len())
                .ok_or_else(|| {
                    limit(
                        "total_replacement_source_bytes",
                        MAX_TOTAL_REPLACEMENT_SOURCE_BYTES,
                    )
                })?;
            if changed_bytes > MAX_TOTAL_REPLACEMENT_SOURCE_BYTES {
                return Err(limit(
                    "total_replacement_source_bytes",
                    MAX_TOTAL_REPLACEMENT_SOURCE_BYTES,
                ));
            }
            replacement
        } else {
            reserve_operations(file.source.len())?;
            file.source.clone()
        };
        sources.push(semantic_workspace::SemanticWorkspaceSource {
            path: file.path.clone(),
            source,
        });
    }
    Ok((operations, sources))
}

fn finish(
    candidate_files: Vec<semantic_workspace::SemanticWorkspaceFileFact>,
    base: ReplayFacts<'_>,
    candidate_view: &workspace_graph::WorkspaceGraphOperationView,
    operations: &[Operation],
) -> Result<Vec<semantic_workspace::SemanticWorkspaceSource>, Vec<Diagnostic>> {
    replay_facts(base, candidate_view.into(), operations)?;
    reserve_operations(
        candidate_files.len() * std::mem::size_of::<semantic_workspace::SemanticWorkspaceSource>(),
    )?;
    candidate_files
        .into_iter()
        .map(|file| {
            reserve_operations(file.path().len() + file.source().len())?;
            Ok(semantic_workspace::SemanticWorkspaceSource {
                path: file.path().to_owned(),
                source: file.source().to_owned(),
            })
        })
        .collect()
}

/// One name for the budget of a rename, whichever builder used it up.
fn rename_limit(diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    match diagnostics.as_slice() {
        [only]
            if only.code == "SPX-G171"
                && only
                    .message
                    .starts_with("Workspace Semantic Graph `change_builder_bytes` exceeds ") =>
        {
            limit(BYTES, MAX_RENAME_BYTES)
        }
        _ => diagnostics,
    }
}

fn source_subject<'a>(
    program: &'a crate::ast::Program,
    target: &str,
) -> Option<(DeclarationSubject, &'a str)> {
    use crate::ast::TypeDeclarationKind;
    for declaration in &program.types {
        if !declaration.explicit_id {
            continue;
        }
        match &declaration.kind {
            TypeDeclarationKind::Record { fields } => {
                if declaration.stable_id == target {
                    return Some((DeclarationSubject::Record, &declaration.name));
                }
                if let Some(field) = fields
                    .iter()
                    .find(|field| field.explicit_id && field.stable_id == target)
                {
                    return Some((DeclarationSubject::RecordField, &field.name));
                }
            }
            TypeDeclarationKind::Variant { cases } => {
                if declaration.stable_id == target {
                    return Some((DeclarationSubject::Variant, &declaration.name));
                }
                for case in cases.iter().filter(|case| case.explicit_id) {
                    if case.stable_id == target {
                        return Some((DeclarationSubject::VariantCase, &case.name));
                    }
                    if let Some(field) = case
                        .fields
                        .iter()
                        .find(|field| field.explicit_id && field.stable_id == target)
                    {
                        return Some((DeclarationSubject::VariantField, &field.name));
                    }
                }
            }
            TypeDeclarationKind::Class { fields, methods } => {
                if declaration.stable_id == target {
                    return Some((DeclarationSubject::Class, &declaration.name));
                }
                if let Some(field) = fields
                    .iter()
                    .find(|field| field.explicit_id && field.stable_id == target)
                {
                    return Some((DeclarationSubject::ClassField, &field.name));
                }
                if let Some(method) = methods
                    .iter()
                    .find(|method| method.explicit_id && method.stable_id == target)
                {
                    return Some((DeclarationSubject::Method, &method.name));
                }
            }
            _ => {}
        }
    }
    None
}
