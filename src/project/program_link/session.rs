//! The held inputs of a Project for one request of an expression session
//! (`docs/EVAL-SESSION-V1.md`).
//!
//! A session adds one function to a copy of a selected source. The join then
//! gives that function the imports of its module and nothing else, and the
//! part of the program that it reaches is written out as one explicit module.
//! A session may also hold edited texts of listed sources. They stand in for
//! the held ones in memory only. No file is changed.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use super::{exports, joinable, link_sources, Inputs, ProjectProgram, Refusal};
use crate::ast::{ExprKind, Program, Statement};
use crate::diagnostic::Diagnostic;
use crate::digest_hex::framed_values_digest;
use crate::project::{
    build, capacity, snapshot_building, standard_dependencies, with_snapshot_operation,
    ProjectHostAccess, MAX_TOTAL_SOURCE_BYTES,
};
use crate::semantic_workspace::SemanticWorkspaceSource;

const REVISION_DOMAIN: &[u8] = b"semaprax.eval-session-project.v1\0";

/// The authenticated manifest and sources of a Project, dependencies included.
pub struct ProjectSessionInputs<'a> {
    inputs: &'a Inputs,
    root: &'a Path,
    revision: String,
    /// Texts that stand in for listed sources, by path.
    edits: BTreeMap<String, Arc<str>>,
}

/// A function of a selected source with what it reaches, as one module.
pub struct ProjectSessionEntry {
    /// The canonical text of that module. It has no import.
    pub source: String,
    /// The spelling there of the last name that the function binds.
    pub binding: Option<String>,
    joined: ProjectProgram,
}

/// Load a Project and lend its inputs to `operation`. They are rechecked when
/// it returns, so no result describes sources that changed in the meantime.
pub fn with_session_inputs<T>(
    manifest_path: &Path,
    operation: impl FnOnce(&ProjectSessionInputs<'_>) -> Result<T, Vec<Diagnostic>>,
) -> Result<T, Vec<Diagnostic>> {
    let (snapshot, ()) = snapshot_building::load_snapshot_building_with_controls(
        manifest_path,
        ProjectHostAccess::Generic,
        |manifest, mut sources, _| {
            if !joinable(&manifest) {
                return Err(unjoined());
            }
            standard_dependencies::extend_sources(&manifest, &mut sources)?;
            Ok::<_, Refusal>((Arc::new(Inputs { manifest, sources }), ()))
        },
    )?;
    with_snapshot_operation(snapshot, |held| {
        let inputs: &Inputs = &held.revision;
        operation(&ProjectSessionInputs {
            inputs,
            root: &held.root,
            revision: revision(inputs),
            edits: BTreeMap::new(),
        })
    })
}

fn revision(inputs: &Inputs) -> String {
    let manifest = inputs.manifest.to_canonical_toml();
    let mut frames = vec![manifest.as_str()];
    for source in &inputs.sources {
        frames.extend([source.path.as_str(), source.source.as_str()]);
    }
    framed_values_digest(REVISION_DOMAIN, &frames)
}

fn unjoined() -> Refusal {
    vec![Diagnostic::io(
        "SPX-G172",
        "this Project does not join as one program, so it has no expression session",
    )
    .with_help(
        "a Project without a `profile`, test packages, native law sources, interfaces and \
         agents does",
    )]
}

impl<'a> ProjectSessionInputs<'a> {
    /// The digest of the manifest and every held source, dependencies
    /// included. Edited texts are not part of it.
    pub fn revision(&self) -> &str {
        &self.revision
    }

    /// The same held inputs with exactly `edits` in place of listed sources.
    /// `None` where the manifest does not list one of the paths.
    pub fn with_edits(
        &self,
        edits: &BTreeMap<String, Arc<str>>,
    ) -> Option<ProjectSessionInputs<'a>> {
        if !edits.keys().all(|path| self.listed(path)) {
            return None;
        }
        Some(ProjectSessionInputs {
            inputs: self.inputs,
            root: self.root,
            revision: self.revision.clone(),
            edits: edits.clone(),
        })
    }

    fn listed(&self, path: &str) -> bool {
        self.inputs.manifest.sources().iter().any(|own| own == path)
    }

    /// The text of the source that the manifest lists as `path`.
    pub fn source(&self, path: &str) -> Option<&str> {
        if !self.listed(path) {
            return None;
        }
        let mut sources = self.inputs.sources.iter();
        sources
            .find(|source| source.path == path)
            .map(|source| self.text(source))
    }

    /// The edited text of `source`, or the held one.
    fn text<'s>(&'s self, source: &'s SemanticWorkspaceSource) -> &'s str {
        self.edits
            .get(&source.path)
            .map_or(source.source.as_str(), |text| &**text)
    }

    /// The ordinary check of the Project without a session entry. The refusals
    /// of the scalar profile are none here, because the sources are joined.
    pub fn check(&self) -> Result<(), Vec<Diagnostic>> {
        match build::build_owned(&self.inputs.manifest, self.sources(None)) {
            Err(errors) if !ProjectProgram::may_follow(&errors) => Err(errors),
            _ => Ok(()),
        }
    }

    /// Check the Project with `text` in place of the source `path`, and take
    /// the function `entry_id` out of it with what it reaches.
    pub fn link(
        &self,
        path: &str,
        text: &str,
        entry_id: &str,
    ) -> Result<ProjectSessionEntry, Vec<Diagnostic>> {
        let sources = self.sources(Some((path, text)));
        let total = sources.iter().fold(0usize, |size, source| {
            size.saturating_add(source.source.len())
        });
        if total > MAX_TOTAL_SOURCE_BYTES {
            return Err(capacity("total_source_bytes", MAX_TOTAL_SOURCE_BYTES));
        }
        let joined = link_sources(&self.inputs.manifest, &sources, self.root.to_owned()).map_err(
            |refusal| {
                if refusal.is_empty() {
                    unjoined()
                } else {
                    refusal
                }
            },
        )?;
        let part = exports::reached(&joined.joined, &[entry_id.to_owned()]);
        Ok(ProjectSessionEntry {
            source: crate::format::canonical(&part),
            binding: last_binding(&part, entry_id),
            joined,
        })
    }

    fn sources(&self, changed: Option<(&str, &str)>) -> Vec<SemanticWorkspaceSource> {
        let sources = self.inputs.sources.iter();
        sources
            .map(|source| {
                let text = match changed {
                    Some((path, text)) if path == source.path => text,
                    _ => self.text(source),
                };
                SemanticWorkspaceSource::new(source.path.clone(), text.to_owned())
            })
            .collect()
    }
}

impl ProjectSessionEntry {
    /// The warnings of the whole Project, each in its own source.
    pub fn warnings(&self) -> &[Diagnostic] {
        self.joined.warnings()
    }

    /// `text` with the authored spelling of each name.
    pub fn authored(&self, text: &str) -> String {
        self.joined.authored(text)
    }
}

/// A name that another module also spells is changed by the join, so the
/// caller cannot know how the explicit module spells it.
fn last_binding(program: &Program, entry_id: &str) -> Option<String> {
    let mut functions = program.functions.iter();
    let entry = functions.find(|function| function.stable_id == entry_id)?;
    let ExprKind::Block { statements, .. } = &entry.body.kind else {
        return None;
    };
    statements
        .iter()
        .rev()
        .find_map(|statement| match statement {
            Statement::Let { name, .. } => Some(name.clone()),
            _ => None,
        })
}
