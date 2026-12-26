//! One line for the names of a file that have no `@id`.
//!
//! A file without identities has a warning for every declaration, case and
//! field. Beside one error they are most of what a reader gets, and all say the
//! same, so the readable form counts them. `--json` keeps each one.

use std::borrow::Cow;

use semaprax::diagnostic::Diagnostic;

fn automatic(found: &Diagnostic) -> bool {
    !found.severity.is_error()
        && found
            .message
            .contains("has an automatic identity that changes")
}

/// `errors` with two or more such warnings of one file as one, where the first
/// of them stands.
pub(crate) fn folded(errors: &[Diagnostic]) -> Cow<'_, [Diagnostic]> {
    if errors.iter().filter(|found| automatic(found)).count() < 2 {
        return Cow::Borrowed(errors);
    }
    let mut kept = Vec::with_capacity(errors.len());
    let mut seen: Vec<Option<&str>> = Vec::new();
    for found in errors {
        let path = found.path.as_deref();
        let same = || {
            errors
                .iter()
                .filter(|other| automatic(other) && other.path.as_deref() == path)
        };
        let (true, Some(span)) = (automatic(found) && same().count() > 1, found.span) else {
            kept.push(found.clone());
            continue;
        };
        if seen.contains(&path) {
            continue;
        }
        seen.push(path);
        let mut note = Diagnostic::warning(
            found.code,
            format!(
                "{} names have automatic identities that change when renamed",
                same().count()
            ),
            span,
        )
        .with_help(
            "add @id(\"your.namespace.name\") before a declaration whose identity must stay",
        );
        if let Some(path) = path {
            note = note.at_path(path);
        }
        kept.push(note);
    }
    Cow::Owned(kept)
}

#[cfg(test)]
mod tests {
    use super::folded;
    use semaprax::ast::Span;
    use semaprax::diagnostic::Diagnostic;

    #[test]
    fn many_automatic_identities_are_one_line_for_each_file() {
        let span = Span {
            start: 0,
            end: 1,
            line: 1,
            column: 1,
        };
        let name = |name: &str, path: &str| {
            Diagnostic::warning(
                "SPX-S103",
                format!("function `{name}` has an automatic identity that changes when renamed"),
                span,
            )
            .at_path(path)
        };
        let error = Diagnostic::error("SPX-T203", "no such method", span).at_path("a.spx");
        let all = [
            name("f", "a.spx"),
            error,
            name("g", "a.spx"),
            name("h", "b.spx"),
        ];
        let found = folded(&all);
        let shown: Vec<_> = found
            .iter()
            .map(|found| found.message.to_string())
            .collect();
        assert_eq!(
            shown,
            [
                "2 names have automatic identities that change when renamed",
                "no such method",
                "function `h` has an automatic identity that changes when renamed",
            ]
        );
        assert_eq!(folded(&all[..2]).len(), 2);
    }
}
