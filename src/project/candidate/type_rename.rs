//! Source-only nominal and member display renames through the shared authenticated
//! Operations occurrence planner. No second index or publication route.
use crate::ast::{ModuleUseKind, Program, Type, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;
use crate::project::canonical_sources::program_sources;
use crate::project::ProjectRevision;
use crate::semantic_workspace::SemanticWorkspaceSource;
use crate::semantic_workspace_operations::{NominalRenamePlan, NominalRenameSide};
use crate::workspace_graph::WorkspaceSource;
use serde_json::Value;
use std::collections::BTreeMap;

use super::{intent, parse_revision};

type Result<T> = std::result::Result<T, Vec<Diagnostic>>;

/// Invocation-local output of the Operations planner; never caller supplied.
pub(super) struct NominalRename<'a> {
    sources: Vec<SemanticWorkspaceSource>,
    plan: NominalRenamePlan<'a>,
}

impl NominalRename<'_> {
    /// The planned sources. The plan kept their comments, and its spans are no
    /// longer those of the base.
    pub(super) fn sources(&self) -> &[SemanticWorkspaceSource] {
        &self.sources
    }
}

/// Eligibility is source ownership/kind discovery, not a guarantee that an
/// arbitrary name or every reference form passes the shared replay engine.
pub(super) fn eligible(revision: &ProjectRevision, target: &str) -> Result<bool> {
    selects(&parse_revision(revision)?, target)
}

/// The same over the parsed sources of a revision.
pub(super) fn selects(programs: &[Program], target: &str) -> Result<bool> {
    Ok(selection(programs, target)?.is_some())
}

/// What the planner and its replay read of one checked revision.
fn side(revision: &ProjectRevision, programs: Vec<Program>) -> NominalRenameSide<'_> {
    NominalRenameSide {
        programs,
        sources: program_sources(revision)
            .map(|source| WorkspaceSource {
                path: source.path().to_owned(),
                source: source.source().to_owned(),
            })
            .collect(),
        modules: revision.semantic.image_modules(),
        declarations: revision.semantic.image_declarations(),
        edges: revision.semantic.image_edges(),
    }
}

/// Member-specific discovery uses the same source ancestry rules as apply.
pub(super) fn member_kind(
    revision: &ProjectRevision,
    target: &str,
) -> Result<Option<&'static str>> {
    let programs = parse_revision(revision)?;
    Ok(selection(&programs, target)?.and_then(|selected| selected.member_kind))
}

/// The declaration that a rename of a type requires in the source.
pub(super) fn owner_constraint(revision: &ProjectRevision, target: &str) -> Result<&'static str> {
    let programs = parse_revision(revision)?;
    let class = programs
        .iter()
        .flat_map(|program| &program.types)
        .any(|ty| ty.stable_id == target && matches!(ty.kind, TypeDeclarationKind::Class { .. }));
    Ok(if class {
        "source_class_owner"
    } else {
        "source_record_or_variant_owner"
    })
}

struct Selection<'a> {
    name: &'a str,
    member_kind: Option<&'static str>,
}

fn selection<'a>(programs: &'a [Program], target: &str) -> Result<Option<Selection<'a>>> {
    let mut found = None;
    let mut retain = |id: &str, explicit: bool, name: &'a str, member_kind| {
        if explicit && id == target {
            if found.is_some() {
                return Err(invalid("candidate nominal rename identity is ambiguous"));
            }
            found = Some(Selection { name, member_kind });
        }
        Ok(())
    };
    for program in programs {
        for declaration in &program.types {
            if !declaration.explicit_id {
                continue;
            }
            match &declaration.kind {
                TypeDeclarationKind::Record { fields } => {
                    retain(&declaration.stable_id, true, &declaration.name, None)?;
                    for field in fields {
                        retain(
                            &field.stable_id,
                            field.explicit_id,
                            &field.name,
                            Some("record_field"),
                        )?;
                    }
                }
                TypeDeclarationKind::Variant { cases } => {
                    retain(&declaration.stable_id, true, &declaration.name, None)?;
                    for case in cases {
                        if !case.explicit_id {
                            continue;
                        }
                        retain(&case.stable_id, true, &case.name, Some("variant_case"))?;
                        for field in &case.fields {
                            retain(
                                &field.stable_id,
                                field.explicit_id,
                                &field.name,
                                Some("variant_field"),
                            )?;
                        }
                    }
                }
                TypeDeclarationKind::Class { fields, methods } => {
                    retain(&declaration.stable_id, true, &declaration.name, None)?;
                    for field in fields {
                        retain(
                            &field.stable_id,
                            field.explicit_id,
                            &field.name,
                            Some("class_field"),
                        )?;
                    }
                    for method in methods {
                        retain(
                            &method.stable_id,
                            method.explicit_id,
                            &method.name,
                            Some("method"),
                        )?;
                    }
                }
                TypeDeclarationKind::Resource { .. } => {}
            }
        }
    }
    Ok(found)
}

/// An override has the name of the method it replaces, and nothing else joins
/// the two. A rename of one of them would separate them, and a new name that an
/// ancestor or a descendant uses would join two methods. No call shows either.
pub(super) fn method_stands_alone<'a>(
    programs: &'a [Program],
    target: &str,
    name: &str,
) -> Result<()> {
    let mut classes = BTreeMap::new();
    let mut found = None;
    for program in programs {
        for declaration in &program.types {
            let TypeDeclarationKind::Class { methods, .. } = &declaration.kind else {
                continue;
            };
            let id = declaration.stable_id.as_str();
            if let Some(method) = methods.iter().find(|method| method.stable_id == target) {
                found = Some((id, method.name.as_str()));
            }
            let parent = match &declaration.extends {
                Some(Type::Named { name, .. }) => {
                    let local = program.types.iter().find(|ty| ty.name == *name);
                    let import = program
                        .module_uses
                        .iter()
                        .find(|import| import.kind == ModuleUseKind::Type && import.alias == *name);
                    let parent = local
                        .map(|ty| ty.stable_id.as_str())
                        .or(import.map(|import| import.persistent_id.as_str()));
                    Some(parent.ok_or_else(|| invalid("candidate method rename has no parent"))?)
                }
                Some(_) => return Err(invalid("candidate method rename has no parent")),
                None => None,
            };
            classes.insert(id, (parent, methods));
        }
    }
    let Some((owner, old)) = found else {
        return Ok(());
    };
    let extends = |mut child: &'a str, ancestor: &str| {
        for _ in 0..classes.len() {
            match classes.get(child).and_then(|(parent, _)| *parent) {
                Some(parent) if parent == ancestor => return true,
                Some(parent) => child = parent,
                None => return false,
            }
        }
        false
    };
    for (id, (_, methods)) in &classes {
        if (extends(*id, owner) || extends(owner, *id))
            && methods
                .iter()
                .any(|method| method.name == old || method.name == name)
        {
            return Err(invalid(
                "candidate method rename would split or join an override: an ancestor or a descendant of the class declares a method of the old or the new name",
            ));
        }
    }
    Ok(())
}

pub(super) fn apply<'a>(
    revision: &'a ProjectRevision,
    programs: &mut [Program],
    request: &Value,
) -> Result<(intent::IntentSummary, NominalRename<'a>)> {
    let object = request
        .as_object()
        .ok_or_else(|| invalid("candidate nominal rename must be an object"))?;
    if object.len() != 3
        || ["kind", "target", "name"]
            .iter()
            .any(|key| !object.contains_key(*key))
        || request["kind"] != "rename_declaration"
    {
        return Err(invalid(
            "candidate nominal rename has missing or unknown fields",
        ));
    }
    let target = request["target"]
        .as_str()
        .ok_or_else(|| invalid("candidate nominal rename requires a stable identity"))?;
    if target.is_empty() || target.len() > intent::MAX_ID_BYTES || target.contains('\0') {
        return Err(invalid(
            "candidate nominal rename identity exceeds its grammar",
        ));
    }
    let name = intent::identifier(
        request["name"]
            .as_str()
            .ok_or_else(|| invalid("candidate nominal rename requires a display name"))?,
    )?;
    let old = selection(programs, target)?.ok_or_else(|| {
        invalid("candidate nominal rename requires an explicit record, variant, class or member ancestry")
    })?;
    if old.name == name {
        return Err(invalid(
            "candidate declaration rename must change its display name",
        ));
    }
    if old.member_kind == Some("method") {
        method_stands_alone(programs, target, name)?;
    }
    let (sources, plan) = crate::semantic_workspace_operations::derive_nominal_rename(
        side(revision, programs.to_vec()),
        revision.manifest().entry(),
        target,
        name,
    )?;
    if sources.len() != programs.len()
        || sources
            .iter()
            .zip(programs.iter())
            .any(|(source, program)| source.path != program.path)
    {
        return Err(invalid(
            "candidate nominal rename changed the canonical source inventory",
        ));
    }
    // Preserve canonical source as the sole handoff. Candidate apply builds the
    // complete Project from it, replays that build, and then `validate`
    // compares the result with the base.
    for (program, source) in programs.iter_mut().zip(&sources) {
        *program = crate::parse(&source.source, &source.path).map_err(|error| vec![error])?;
    }
    Ok((
        intent::IntentSummary {
            target_id: target.to_owned(),
            kind: "rename_declaration".to_owned(),
            migrated_calls: 0,
        },
        NominalRename { sources, plan },
    ))
}

/// `programs` are the parsed sources of the checked candidate `after`.
pub(super) fn validate(
    after: &ProjectRevision,
    programs: &[Program],
    rename: &NominalRename<'_>,
) -> Result<()> {
    if rename.sources.len() != program_sources(after).count()
        || rename
            .sources
            .iter()
            .zip(program_sources(after))
            .any(|(expected, actual)| {
                expected.path != actual.path() || expected.source != actual.source()
            })
    {
        return Err(invalid(
            "candidate nominal rename disagrees with its replayed source plan",
        ));
    }
    // Identities, occurrences, names, normalized meaning and edges.
    rename.plan.replay(side(after, programs.to_vec()))
}

fn invalid(message: &'static str) -> Vec<Diagnostic> {
    vec![Diagnostic::io("SPX-G225", message)]
}
