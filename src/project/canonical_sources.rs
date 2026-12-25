//! Which sources a Universal Semantic Transaction operation must find
//! canonical, comments included, and why that is not the whole workspace.
//!
//! Shared by the v1 kernel (`semantic_transaction.rs`) and the v2 kernel
//! (`semantic_transaction_v2.rs`) so the same differential, rewrite-domain
//! rule governs both wire formats identically -- porting #274's fix to v2
//! (issue #277) is exactly reusing this module rather than re-deriving the
//! rule a second time.

use std::collections::BTreeMap;
use std::path::Path;

use crate::ast::Program;
use crate::diagnostic::Diagnostic;
use crate::lexer::Comments;

use super::{ProjectRevision, ProjectSource};

/// The sources that hold declarations of the language. A law source has a
/// grammar of its own, and no operation selects or rewrites it.
pub(super) fn program_sources(revision: &ProjectRevision) -> impl Iterator<Item = &ProjectSource> {
    let sources = revision.sources().iter();
    sources.filter(|source| source.source_graph_schema() != "semaprax.native-law.v1")
}

/// Canonical source is required of exactly the sources an operation
/// **rewrites**, not of the complete workspace (issue #274, #277), and every
/// comment of such a source must still be there afterwards (#3034).
///
/// `materialize` preserves an untouched source's exact base bytes, so a source
/// whose candidate bytes equal its base bytes lost nothing, and needs no
/// requirement at all. Bundled dependency source is immutable, reaches
/// `revision.sources()` through `standard_dependencies::extend_sources`, and
/// carries comments no project can edit; it falls under this case.
///
/// A source the candidate actually rewrote keeps its comments through the
/// placement of `candidate::source_comments`. The checks here do not trust
/// that: both sides must be canonical with their comments, so the rewrite is
/// the operation's own intent and never an incidental reformat, and each
/// comment of the base must occur in the candidate. A dropped source must have
/// had none. This check fails closed on anything it cannot pair.
///
/// `exempt_path`, when given, is skipped entirely regardless of whether it
/// was rewritten: its caller has already validated that one source under its
/// own policy. `ReplaceExpression` v2 proves the splice of its single edited
/// source byte-for-byte. v1 has no such path and always passes `None`.
///
/// `replaced_body` names the function whose complete body the operation
/// replaces. The caller stated that body with its comments, so they may go.
pub(super) fn require_canonical_rewrites(
    base: &ProjectRevision,
    candidate: &ProjectRevision,
    exempt_path: Option<&str>,
    replaced_body: Option<&str>,
) -> Result<(), Vec<Diagnostic>> {
    let base_sources = base
        .sources()
        .iter()
        .map(|source| (source.path(), source.source()))
        .collect::<BTreeMap<_, _>>();
    for source in candidate.sources() {
        if Some(source.path()) == exempt_path {
            continue;
        }
        let before = match base_sources.get(source.path()).copied() {
            // Byte-identical to the base: `materialize` preserved it
            // verbatim, so no comment and no formatting choice was lost and
            // this source carries no requirement.
            Some(base_source) if base_source == source.source() => continue,
            Some(base_source) => Some(canonical_source(source.path(), base_source)?),
            None => None,
        };
        let (_, after) = canonical_source(source.path(), source.source())?;
        if let Some((program, comments)) = before {
            require_kept_comments(source.path(), &program, &comments, &after, replaced_body)?;
        }
    }
    // A base source the candidate no longer carries had its bytes discarded
    // rather than preserved, so it is a rewrite too.
    for (path, base_source) in &base_sources {
        if Some(*path) == exempt_path {
            continue;
        }
        if !candidate
            .sources()
            .iter()
            .any(|candidate_source| candidate_source.path() == *path)
        {
            let (program, comments) = canonical_source(path, base_source)?;
            require_kept_comments(path, &program, &comments, &Comments::default(), None)?;
        }
    }
    Ok(())
}

fn require_kept_comments(
    path: &str,
    program: &Program,
    before: &Comments,
    after: &Comments,
    replaced_body: Option<&str>,
) -> Result<(), Vec<Diagnostic>> {
    let replaced = replaced_body.and_then(|target| {
        let function = program.functions.iter().find(|f| f.stable_id == target)?;
        Some(function.body.span)
    });
    let mut kept = BTreeMap::<&str, usize>::new();
    for comment in &after.items {
        *kept.entry(comment.text.trim_end()).or_default() += 1;
    }
    for comment in &before.items {
        if replaced.is_some_and(|body| (body.start..body.end).contains(&comment.offset)) {
            continue;
        }
        match kept.get_mut(comment.text.trim_end()) {
            Some(count) if *count > 0 => *count -= 1,
            _ => {
                return Err(vec![Diagnostic::io(
                    "SPX-G525",
                    format!(
                        "semantic transaction would lose the comment on line {} of `{path}`",
                        comment.line
                    ),
                )
                .with_help(
                    "move the comment to a line of its own above the declaration",
                )])
            }
        }
    }
    Ok(())
}

fn canonical_source(path: &str, source: &str) -> Result<(Program, Comments), Vec<Diagnostic>> {
    let (program, comments) =
        crate::parse_with_comments(source, Path::new(path)).map_err(|error| vec![error])?;
    if crate::format::comments::canonical_with_comments(&program, &comments) != source {
        return Err(vec![Diagnostic::io(
            "SPX-G525",
            format!(
                "semantic transaction rewrites `{path}`, which is not formatted as `semaprax fmt` \
                 formats it"
            ),
        )
        .with_help("run `semaprax fmt` on the Project and repeat the change")]);
    }
    Ok((program, comments))
}

/// Advisory, discovery-side form of the same rule: the one source a v1
/// operation on `target` would rewrite must be canonical. Kept separate from
/// [`require_canonical_rewrites`] because discovery has no candidate to diff
/// against. No operation rewrites a source of a dependency.
pub(super) fn canonical_rewrite_domain(revision: &ProjectRevision, owner: Option<&str>) -> bool {
    let Some(owner) = owner else {
        return false;
    };
    revision
        .sources()
        .iter()
        .find(|source| {
            source.path() == owner && revision.manifest().sources().iter().any(|p| p == owner)
        })
        .is_some_and(|source| canonical_source(source.path(), source.source()).is_ok())
}
