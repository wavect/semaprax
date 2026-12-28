//! The comments of a source that an intention rewrites.
//!
//! The mutated program keeps the spans of the base source on every item the
//! intention left in place, so the placement of the base comments still names
//! those items. A comment inside replaced or removed text goes with that text.
use std::collections::BTreeMap;
use std::path::Path;

use super::ProjectRevision;
use crate::ast::Program;
use crate::diagnostic::Diagnostic;
use crate::format::{self, comments};
use crate::semantic_workspace::SemanticWorkspaceSource;

/// Whether `programs`, an independent repetition of an intention on `before`,
/// give exactly the sources of `after`. A source the intention did not change
/// keeps its bytes, comments included.
pub(super) fn reconstructs(
    before: &ProjectRevision,
    programs: &[Program],
    after: &ProjectRevision,
) -> Result<bool, Vec<Diagnostic>> {
    let expected = super::materialize(before, programs, &[])?;
    Ok(expected.len() == after.sources().len()
        && expected
            .iter()
            .zip(after.sources())
            .all(|(expected, actual)| {
                expected.path == actual.path() && expected.source == actual.source()
            }))
}

/// A candidate changes the sources of the manifest. A source of a dependency
/// belongs to its package: a change of it could be checked and never applied.
pub(super) fn require_own_sources(
    base: &ProjectRevision,
    sources: &[SemanticWorkspaceSource],
) -> Result<(), Vec<Diagnostic>> {
    let foreign = base.sources().iter().any(|before| {
        let manifest = base.manifest();
        !manifest
            .sources()
            .iter()
            .chain(manifest.law_sources())
            .any(|path| path == before.path())
            && sources
                .iter()
                .any(|after| after.path == before.path() && after.source != before.source())
    });
    if foreign {
        return Err(super::invalid(
            "candidate intention changes a source of a dependency, which only its own package can change",
        ));
    }
    Ok(())
}

/// The commented text of a rewritten source, or `None` when it has no comments.
/// `canonical` is its complete canonical text without them.
pub(super) fn kept(
    base: Option<&str>,
    planned: &[SemanticWorkspaceSource],
    program: &Program,
    canonical: &str,
) -> Option<String> {
    match planned.iter().find(|source| source.path == program.path) {
        Some(plan) => {
            let parsed = crate::parse(&plan.source, &plan.path).ok()?;
            (format::canonical(&parsed) == canonical).then(|| plan.source.clone())
        }
        None => restored(base?, program, canonical),
    }
}

/// `program` with the comments of `base`, or `None` when `base` has none or
/// the result is not a canonical source with exactly the meaning of
/// `canonical`. An item from elsewhere can have the position of a base item;
/// it would repeat a comment, and that is refused here too.
fn restored(base: &str, program: &Program, canonical: &str) -> Option<String> {
    let path = Path::new(&program.path);
    let (base_program, base_comments) = crate::parse_with_comments(base, path).ok()?;
    if base_comments.items.is_empty() {
        return None;
    }
    let placement = comments::Placement::new(&base_program, &base_comments);
    let mut source = crate::bounded_output::CappedString::new();
    format::write_canonical_commented(program, &placement, &mut source);
    let mut source = source.into_string();
    // The parser can read a short form and print its explicit one, once.
    for _ in 0..2 {
        let (parsed, kept) = crate::parse_with_comments(&source, path).ok()?;
        let settled = comments::canonical_with_comments(&parsed, &kept);
        if settled == source {
            let mut left = BTreeMap::<&str, usize>::new();
            for comment in &base_comments.items {
                *left.entry(comment.text.trim_end()).or_default() += 1;
            }
            let once = kept.items.iter().all(|comment| {
                left.get_mut(comment.text.trim_end())
                    .and_then(|count| count.checked_sub(1).map(|rest| *count = rest))
                    .is_some()
            });
            return (once && format::canonical(&parsed) == canonical).then_some(source);
        }
        source = settled;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::restored;

    const BASE: &str = "// top\nmodule app.c;\n\n// adds\n@id(\"c.add\")\nfn add(a: i64, b: i64) -> i64\n{\n    // the sum\n    a + b\n}\n\n// starts\n@id(\"c.main\")\nfn main() -> i64\n{\n    add(1, 2)\n}\n// end\n";

    #[test]
    fn a_changed_name_keeps_every_comment() {
        let mut program = crate::parse(BASE, "c.spx").unwrap();
        program.functions[0].params[0].name = "a".to_owned();
        program.functions[1].name = "other".to_owned();
        let canonical = crate::format::canonical(&program);
        assert_eq!(
            restored(BASE, &program, &canonical).unwrap(),
            BASE.replace("fn main", "fn other")
        );
    }

    #[test]
    fn a_removed_item_takes_its_comments_and_a_foreign_one_repeats_none() {
        let mut program = crate::parse(BASE, "c.spx").unwrap();
        let main = program.functions.pop().unwrap();
        let canonical = crate::format::canonical(&program);
        let text = restored(BASE, &program, &canonical).unwrap();
        assert!(text.contains("// the sum") && !text.contains("// starts"));

        program.functions.push(main.clone());
        let mut foreign = main;
        foreign.stable_id = "c.other".to_owned();
        foreign.name = "other".to_owned();
        program.functions.push(foreign);
        let canonical = crate::format::canonical(&program);
        assert_eq!(restored(BASE, &program, &canonical), None);
    }
}
