//! Exact source review over an immutable candidate, without authority.
use std::sync::Arc;

use serde_json::json;

use super::{capacity, invalid, wire, ProjectCandidate};
use crate::diagnostic::Diagnostic;
use crate::project::MAX_SOURCES;

pub const PROJECT_CANDIDATE_SOURCE_REVIEW_SCHEMA: &str =
    "semaprax.project-candidate-source-review.v1";
pub const MAX_PROJECT_CANDIDATE_SOURCE_REVIEW_BYTES: usize = 16 * 1024 * 1024;
const REPORT_DOMAIN: &[u8] = b"semaprax.project-candidate-source-review.v1\0";
const DIFF_DOMAIN: &[u8] = b"semaprax.candidate.source-diff.v1\0";

impl ProjectCandidate {
    /// Return the complete changed-source review after deriving the sources
    /// again from the base and the history. Exact base and replacement texts come
    /// from the retained revisions, never a parsed heterogeneous report or live
    /// files.
    ///
    /// The closed report has at most sixteen changed files and sixteen MiB of
    /// canonical JSON including its final LF. The digest binds the canonical
    /// report without its own digest field. It is evidence, not an edit, commit
    /// approval, saved-editor-buffer claim, or authority to resolve file paths.
    pub fn source_review(&self, expected_candidate: &str) -> Result<String, Vec<Diagnostic>> {
        self.source_review_shared(expected_candidate)
            .map(|report| report.to_string())
    }

    /// One bounded immutable report per candidate, shared by chunk readers.
    /// Selector authentication precedes cache access, including cached failures.
    /// Initialization applies the history to fresh candidates whose empty caches
    /// are not queried, so it cannot wait on itself.
    pub(crate) fn source_review_shared(
        &self,
        expected_candidate: &str,
    ) -> Result<Arc<str>, Vec<Diagnostic>> {
        self.require_candidate(expected_candidate)?;
        self.source_review_cache
            .get_or_init(|| self.build_source_review().map(Arc::<str>::from))
            .clone()
    }

    fn build_source_review(&self) -> Result<String, Vec<Diagnostic>> {
        self.require_rederived_sources()?;
        if self.base.manifest().to_canonical_toml() != self.revision.manifest().to_canonical_toml()
            || self.base.sources().len() != self.revision.sources().len()
        {
            return Err(invalid("candidate source review requires the unchanged complete manifest and source inventory"));
        }

        let mut files = Vec::new();
        let mut previous = None;
        let mut remaining = MAX_PROJECT_CANDIDATE_SOURCE_REVIEW_BYTES;
        for (before, after) in self.base.sources().iter().zip(self.revision.sources()) {
            let path = before.path();
            if path != after.path()
                || previous.is_some_and(|previous| previous >= path)
                || path.len() > 240
                || !path.ends_with(".spx")
                || !crate::workspace::evidence_path_is_valid(path)
            {
                return Err(invalid(
                    "candidate source review inventory is not one ordered set of source paths",
                ));
            }
            previous = Some(path);
            if crate::review::source_digest(before.source().as_bytes()) != before.source_digest()
                || crate::review::source_digest(after.source().as_bytes()) != after.source_digest()
            {
                return Err(invalid(
                    "candidate source review source digest is inconsistent",
                ));
            }
            if before.source() == after.source() {
                continue;
            }
            // The report's ceiling applies to changed-source rows, not the
            // complete dependency closure being compared. Large retained
            // projects may safely contribute unchanged sources: every entry
            // is still rederived, ordered, and digest-checked above, while only
            // changed bytes enter the bounded review artifact.
            if files.len() == MAX_SOURCES {
                return Err(capacity(
                    "candidate source review exceeds sixteen changed files",
                ));
            }
            // A lower bound prevents cloning source text that cannot fit the
            // report even before JSON escaping and the diff are considered.
            let text_bytes = before
                .source()
                .len()
                .checked_add(after.source().len())
                .ok_or_else(|| capacity("candidate source review source size overflow"))?;
            if text_bytes > remaining {
                return Err(capacity("candidate source review texts exceed sixteen MiB"));
            }
            let diff = wire::source_diff(path, before.source(), after.source())?;
            if diff.len() > remaining.saturating_sub(text_bytes) {
                return Err(capacity("candidate source review diff exceeds sixteen MiB"));
            }
            let row = json!({
                "path":path,
                "base_source":before.source(),
                "candidate_source":after.source(),
                "base_digest":before.source_digest(),
                "candidate_digest":after.source_digest(),
                "source_diff_digest":wire::digest(DIFF_DOMAIN,diff.as_bytes()),
                "source_diff":diff,
            });
            // The row LF costs the same one byte as its array separator; the
            // final complete render independently checks root and digest bytes.
            remaining -= wire::rendered_len(&row, remaining)?;
            files.push(row);
        }
        let mut report = json!({
            "schema":PROJECT_CANDIDATE_SOURCE_REVIEW_SCHEMA,
            "base_project_revision":self.base.project_revision(),
            "candidate_project_revision":self.revision.project_revision(),
            "candidate_revision":self.candidate_digest(),
            "source_authority":false,
            "files":files,
        });
        let core = wire::render_mut(&mut report, MAX_PROJECT_CANDIDATE_SOURCE_REVIEW_BYTES)?;
        report["report_revision"] = json!(wire::digest(REPORT_DOMAIN, core.as_bytes()));
        wire::render(report, MAX_PROJECT_CANDIDATE_SOURCE_REVIEW_BYTES)
    }
    /// Apply the history to the base again and require the retained sources.
    ///
    /// `apply` is the only way to a changed candidate, and it built these
    /// sources two times from the text and compared the results. A build is a
    /// function of the manifest and the sources, so equal sources need no third
    /// one. An intention reads the checked revision before it, so every change
    /// but the last is applied in full.
    fn require_rederived_sources(&self) -> Result<(), Vec<Diagnostic>> {
        let mut sources = self
            .base
            .sources()
            .iter()
            .map(|source| (source.path().to_owned(), source.source().to_owned()))
            .collect::<Vec<_>>();
        if let Some((last, earlier)) = self.changes.split_last() {
            let mut before = Self::finish(
                Arc::clone(&self.base),
                Arc::clone(&self.base),
                Vec::new(),
                Vec::new(),
                Arc::clone(&self.base_targets),
                &self.base_targets,
            )?;
            for change in earlier {
                before = before.apply(before.candidate_digest(), change)?;
            }
            super::require_revision(&before.revision, last.base_revision())?;
            sources = before
                .derive(last)?
                .sources
                .into_iter()
                .map(|source| (source.path, source.source))
                .collect();
            sources.sort();
        }
        let retained = self.revision.sources();
        if sources.len() != retained.len()
            || sources
                .iter()
                .zip(retained)
                .any(|((path, text), kept)| path != kept.path() || text != kept.source())
        {
            return Err(super::stale(
                "candidate source review does not derive the retained sources from its history",
            ));
        }
        Ok(())
    }
}
