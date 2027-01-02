//! Checking a Project whose saved sources are in the readable layout
//! (`docs/CANONICAL-COMMENTS-V1.md`).
//!
//! The authenticated loader holds and rechecks the saved files. Only the texts
//! that the build takes are replaced, in memory, by their canonical ones. A
//! source that is not exactly the layout of its canonical text is refused, so
//! no other drift is accepted. The layout changes blanks between tokens only;
//! tokens and comments therefore carry every position back to the saved text.

use std::collections::BTreeMap;
use std::path::Path;

use super::handoff::with_linked_views;
use super::{explain_permits, ProjectProgram, Refusal};
use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::lexer::{lex_with_comments, TokenKind};
use crate::project::{ProjectManifest, ProjectSnapshot};
use crate::semantic_workspace::SemanticWorkspaceSource;
use crate::ProjectRecords;

/// Where the checked canonical texts stand in the saved ones. Sources without
/// an entry were checked as they are.
#[derive(Default)]
pub struct ReadablePlaces {
    files: BTreeMap<String, Moved>,
}

struct Moved {
    canonical: Text,
    written: Text,
    anchors: Vec<Anchor>,
}

/// One token or comment: its canonical bytes and its first saved byte.
struct Anchor {
    start: usize,
    end: usize,
    written: usize,
}

struct Text {
    text: String,
    lines: Vec<usize>,
}

/// Check the Project of `manifest_path`, whose sources are in the layout that
/// `layout` gives a canonical text. `scalar` and `joined` see the canonical
/// Project, as an ordinary check of a canonical copy does, and borrow it only:
/// it takes no part in a publication. Errors are in the terms of the saved
/// texts. What the operation returns is not; the places translate it.
pub fn with_readable_project<T>(
    manifest_path: &Path,
    layout: impl Fn(&str) -> Option<String>,
    scalar: impl FnOnce(&ProjectSnapshot) -> Result<T, Vec<Diagnostic>>,
    joined: impl FnOnce(&ProjectProgram) -> Result<T, Vec<Diagnostic>>,
) -> Result<(T, ReadablePlaces), Vec<Diagnostic>> {
    with_linked_views(
        manifest_path,
        |manifest, sources| admit(manifest, sources, layout),
        |held| scalar(held),
        |_, program| joined(&program),
        |errors, cause| {
            if cause.is_empty() {
                errors.into_iter().map(explain_permits).collect()
            } else {
                cause
            }
        },
    )
}

/// Replace the Project's own readable sources by their canonical texts.
fn admit(
    manifest: &ProjectManifest,
    sources: &mut [SemanticWorkspaceSource],
    layout: impl Fn(&str) -> Option<String>,
) -> Result<ReadablePlaces, Refusal> {
    // Law sources have a grammar of their own and no readable layout.
    let mut own: Vec<&mut SemanticWorkspaceSource> = sources
        .iter_mut()
        .filter(|source| {
            manifest.sources().contains(&source.path)
                && !manifest.law_sources().contains(&source.path)
        })
        .collect();
    own.sort_by(|left, right| left.path.cmp(&right.path));
    let records = ProjectRecords::of(own.iter().map(|source| source.source.as_str()));
    let mut places = ReadablePlaces::default();
    let mut refused = Vec::new();
    for source in own {
        if let Some(missing) = crate::missing_module_header(&source.source, &source.path) {
            return Err(vec![missing]);
        }
        let canonical = crate::formatted_among(&source.source, &source.path, &records)
            .map_err(|error| vec![error])?;
        let expected = layout(&canonical);
        if expected.as_deref() != Some(source.source.as_str()) {
            refused.push(drift(source, expected.as_deref().unwrap_or(&canonical)));
            continue;
        }
        if canonical == source.source {
            continue;
        }
        let written = std::mem::replace(&mut source.source, canonical.clone());
        let Some(moved) = Moved::new(canonical, written) else {
            return Err(vec![Diagnostic::io(
                "SPX-G173",
                "the readable layout and its canonical text hold different tokens",
            )
            .at_path(source.path.clone())]);
        };
        places.files.insert(source.path.clone(), moved);
    }
    if refused.is_empty() {
        Ok(places)
    } else {
        Err(refused)
    }
}

/// The refusal of a source that is not `expected`, at the first difference.
fn drift(source: &SemanticWorkspaceSource, expected: &str) -> Diagnostic {
    let written = &source.source;
    let mut at = written
        .bytes()
        .zip(expected.bytes())
        .take_while(|(left, right)| left == right)
        .count();
    while !written.is_char_boundary(at) {
        at -= 1;
    }
    let (line, column) = Text::new(written.clone()).place(at);
    let span = Span {
        start: at,
        end: at,
        line,
        column,
    };
    Diagnostic::error(
        "SPX-G170",
        format!(
            "Project source `{}` is not in the readable layout",
            source.path
        ),
        span,
    )
    .at_path(source.path.clone())
    .with_help(
        "run `semaprax fmt --readable <project-directory-or-manifest>` to restore the layout, \
         then retry; `semaprax check` without --readable takes the canonical text",
    )
}

impl ReadablePlaces {
    /// `errors` about the canonical texts in the terms of the saved ones.
    /// Apply it once to each diagnostic.
    pub fn locate(&self, errors: Vec<Diagnostic>) -> Vec<Diagnostic> {
        if self.files.is_empty() {
            return errors;
        }
        errors
            .into_iter()
            .map(|error| self.located(error))
            .collect()
    }

    fn located(&self, mut error: Diagnostic) -> Diagnostic {
        let path = error.path.clone();
        let file = |path: Option<&str>| path.and_then(|path| self.files.get(path));
        if let Some(related) = &mut error.related {
            related.update(|locations| {
                for location in locations {
                    if let Some(moved) = file(location.path.as_deref().or(path.as_deref())) {
                        location.span = moved.span(location.span);
                    }
                }
            });
        }
        if let Some(moved) = file(path.as_deref()) {
            error.span = error.span.map(|span| moved.span(span));
            error.message = moved.prose(&error.message).into();
            error.help = error.help.map(|help| moved.prose(&help));
        } else if path.is_none() {
            // A place without its file cannot be carried back.
            error.span = None;
        }
        error
    }
}

impl Moved {
    fn new(canonical: String, written: String) -> Option<Self> {
        let (from, to) = (pieces(&canonical)?, pieces(&written)?);
        if from.len() != to.len()
            || from
                .iter()
                .zip(&to)
                .any(|(&(a, b), &(c, d))| canonical.get(a..b) != written.get(c..d))
        {
            return None;
        }
        let anchors = from
            .into_iter()
            .zip(to)
            .map(|((start, end), (written, _))| Anchor {
                start,
                end,
                written,
            })
            .collect();
        Some(Self {
            canonical: Text::new(canonical),
            written: Text::new(written),
            anchors,
        })
    }

    /// The saved byte of a canonical byte at which something starts.
    fn start(&self, byte: usize) -> usize {
        let after = self.anchors.partition_point(|anchor| anchor.end <= byte);
        match self.anchors.get(after) {
            Some(anchor) => anchor.written + byte.saturating_sub(anchor.start),
            None => self.written.text.len(),
        }
    }

    /// The saved byte of a canonical byte at which something ends.
    fn end(&self, byte: usize) -> usize {
        let after = self.anchors.partition_point(|anchor| anchor.start < byte);
        match after.checked_sub(1).map(|index| &self.anchors[index]) {
            Some(anchor) => anchor.written + byte.min(anchor.end) - anchor.start,
            None => 0,
        }
    }

    /// Synthesized code has no place to move.
    fn span(&self, span: Span) -> Span {
        if span.line == 0 {
            return span;
        }
        let start = self.start(span.start);
        let end = if span.end > span.start {
            self.end(span.end).max(start)
        } else {
            start
        };
        let (line, column) = self.written.place(start);
        Span {
            start,
            end,
            line,
            column,
        }
    }

    /// `text` with the places that it spells as `line 3, column 5` or `at 3:5`
    /// carried back. Quoted source text is left alone.
    fn prose(&self, text: &str) -> String {
        let mut output = String::with_capacity(text.len());
        for (index, part) in text.split('`').enumerate() {
            if index > 0 {
                output.push('`');
            }
            if index % 2 == 1 {
                output.push_str(part);
                continue;
            }
            let mut rest = part;
            while let Some((at, length, separator)) = [("line ", ", column "), ("at ", ":")]
                .iter()
                .filter_map(|(word, separator)| Some((rest.find(word)?, word.len(), *separator)))
                .min()
            {
                let (before, after) = rest.split_at(at + length);
                output.push_str(before);
                rest = after;
                if let Some((line, column, tail)) = pair(after, separator) {
                    if let Some(byte) = self.canonical.byte(line, column) {
                        let (line, column) = self.written.place(self.start(byte));
                        output.push_str(&format!("{line}{separator}{column}"));
                        rest = tail;
                    }
                }
            }
            output.push_str(rest);
        }
        output
    }
}

/// The two numbers around `separator` at the start of `text`, and the rest.
fn pair<'a>(text: &'a str, separator: &str) -> Option<(usize, usize, &'a str)> {
    let number = |text: &'a str| -> Option<(usize, &'a str)> {
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        Some((text[..digits].parse().ok()?, &text[digits..]))
    };
    let (line, rest) = number(text)?;
    let (column, rest) = number(rest.strip_prefix(separator)?)?;
    Some((line, column, rest))
}

/// The bytes of every token and comment, in order.
fn pieces(text: &str) -> Option<Vec<(usize, usize)>> {
    let (tokens, comments) = lex_with_comments(text, "").ok()?;
    let mut pieces: Vec<(usize, usize)> = tokens
        .iter()
        .filter(|token| token.kind != TokenKind::Eof)
        .map(|token| (token.span.start, token.span.end))
        .chain(comments.items.iter().map(|comment| {
            let end = comment.offset + "//".len() + comment.text.len();
            (comment.offset, end)
        }))
        .collect();
    pieces.sort_unstable();
    Some(pieces)
}

impl Text {
    fn new(text: String) -> Self {
        let starts = text.match_indices('\n').map(|(at, _)| at + 1);
        let lines = std::iter::once(0).chain(starts).collect();
        Self { text, lines }
    }

    /// The line and the column of a byte, as the lexer counts them.
    fn place(&self, byte: usize) -> (usize, usize) {
        let byte = byte.min(self.text.len());
        let line = self.lines.partition_point(|start| *start <= byte);
        let before = &self.text.as_bytes()[self.lines[line - 1]..byte];
        // Every scalar has one byte that does not continue another.
        let scalars = before.iter().filter(|byte| (**byte & 0xc0) != 0x80).count();
        (line, scalars + 1)
    }

    fn byte(&self, line: usize, column: usize) -> Option<usize> {
        let start = *self.lines.get(line.checked_sub(1)?)?;
        let text = self.text[start..].split('\n').next()?;
        let (at, _) = text.char_indices().nth(column.checked_sub(1)?)?;
        Some(start + at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANONICAL: &str = "module a;\n// λ one\nfn f() { g(\"é x\", bad) } // end\n";
    const WRITTEN: &str =
        "module a;\n// λ one\nfn f() {\n    g(\n        \"é x\",\n        bad\n    )\n} // end\n";

    fn places() -> ReadablePlaces {
        let moved = Moved::new(CANONICAL.to_owned(), WRITTEN.to_owned()).unwrap();
        ReadablePlaces {
            files: BTreeMap::from([("a.spx".to_owned(), moved)]),
        }
    }

    fn span(text: &str, start: &str, end: &str) -> Span {
        let first = text.find(start).unwrap();
        let (line, column) = Text::new(text.to_owned()).place(first);
        Span {
            start: first,
            end: first + text[first..].find(end).unwrap() + end.len(),
            line,
            column,
        }
    }

    #[test]
    fn spans_and_spelled_places_move_to_the_written_text() {
        for (start, end) in [
            ("bad", "bad"),
            ("g(", ")"),
            ("\"é", "x\""),
            ("x\"", "x\""),
            ("// λ", "one"),
            ("// end", "end"),
            ("module", ";"),
        ] {
            let error = Diagnostic::error("SPX-T202", "m", span(CANONICAL, start, end));
            let located = places().locate(vec![error.at_path("a.spx")]);
            assert_eq!(located[0].span, Some(span(WRITTEN, start, end)), "{start}");
        }
        let error = Diagnostic::error("SPX-T202", "see `at 3:19`", span(CANONICAL, "bad", "bad"))
            .at_path("a.spx")
            .with_help("first at 3:19, then line 3, column 10: format at 9:9");
        let located = places().locate(vec![error]);
        assert_eq!(located[0].message, "see `at 3:19`");
        assert_eq!(
            located[0].help.as_deref(),
            Some("first at 6:9, then line 4, column 5: format at 9:9")
        );
    }

    #[test]
    fn other_files_and_synthesized_code_keep_their_places() {
        let here = span(CANONICAL, "bad", "bad");
        let none = Span { line: 0, ..here };
        let error = |span, path: &str| Diagnostic::error("SPX-T202", "m", span).at_path(path);
        let located = places().locate(vec![error(here, "b.spx"), error(none, "a.spx")]);
        assert_eq!(located[0].span, Some(here));
        assert_eq!(located[1].span, Some(none));
        let pathless = Diagnostic::error("SPX-T202", "m", here);
        assert_eq!(places().locate(vec![pathless])[0].span, None);
    }
}
