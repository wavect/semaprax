//! Source-only reuse of the checked Operations occurrence and replay engine.
//! This private route does not parse or relax the public multi-operation wire.
//!
//! Both sides of a rename are complete checked Projects. Their facts are read
//! from what the Projects retain, so no graph is built for the plan or for its
//! replay.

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

/// The base of a planned rename, kept to compare the checked candidate with it.
pub(crate) struct NominalRenamePlan<'a> {
    operations: [Operation; 1],
    base: RetainedOperationFacts,
    edges: &'a [WorkspaceEdge],
    spent: usize,
}

pub(crate) fn derive_nominal_rename<'a>(
    base: NominalRenameSide<'a>,
    entry_module: &str,
    target: &str,
    name: &str,
) -> Result<
    (
        Vec<semantic_workspace::SemanticWorkspaceSource>,
        NominalRenamePlan<'a>,
    ),
    Vec<Diagnostic>,
> {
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
    let plan = NominalRenamePlan {
        operations,
        base: facts,
        edges: base.edges,
        spent,
    };
    Ok((sources, plan))
}

impl NominalRenamePlan<'_> {
    /// Require that the checked candidate differs from the base in the planned
    /// name only: the same declarations, owners, uses, edges and normalized
    /// text, each with its identity.
    pub(crate) fn replay(&self, candidate: NominalRenameSide<'_>) -> Result<(), Vec<Diagnostic>> {
        let mut spent = self.spent;
        let facts = charged(&mut spent, || {
            workspace_graph::retained_operation_facts(
                candidate.programs,
                &candidate.sources,
                candidate.modules,
                candidate.declarations,
            )
        })?;
        if self.base.modules != facts.modules {
            return Err(replay());
        }
        charged(&mut spent, || {
            replay_facts(
                ReplayFacts::of(&self.base, self.edges),
                ReplayFacts::of(&facts, candidate.edges),
                &self.operations,
            )
        })
    }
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
