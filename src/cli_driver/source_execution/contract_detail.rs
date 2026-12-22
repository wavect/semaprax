//! Human repair facts for a failed contract: which clause of which function
//! was false, and what the call's arguments were. The status line above these
//! lines stays the authority; nothing here selects an outcome or exit code.

use semaprax::ast::Span;
use semaprax::diagnostic::terminal_field;
use semaprax::interpreter::ContractFailureDetail;
use std::path::Path;

/// The most bytes one reported line spends on program text or values.
pub(crate) const MAX_TEXT_BYTES: usize = 4096;

/// `text` cut to `limit` bytes at a character boundary.
pub(crate) fn bounded(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} [{} bytes omitted]", &text[..end], text.len() - end)
}

/// The two lines shared by single-file and Project reports.
pub(crate) fn lines<'a>(
    phase: &str,
    clause: &str,
    function: &str,
    arguments: impl Iterator<Item = (&'a str, &'a str)>,
) -> String {
    let mut listed = arguments
        .map(|(name, value)| format!("{name} = {value}"))
        .collect::<Vec<_>>()
        .join(", ");
    if listed.is_empty() {
        listed.push_str("none");
    }
    format!(
        "  contract: {phase} {} in {function}\n  arguments: {}\n",
        bounded(clause, MAX_TEXT_BYTES),
        bounded(&listed, MAX_TEXT_BYTES)
    )
}

/// The one-line source text of `span`, without control characters.
pub(crate) fn source_text(source: &str, span: Span) -> Option<String> {
    let text = source.get(span.start..span.end)?;
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let shown = if text.contains('\n') {
        joined.as_str()
    } else {
        text
    };
    (!shown.is_empty()).then(|| terminal_field(shown).to_string())
}

/// Detail for a single-file run, or nothing when no clause failed.
pub(crate) fn single_file(
    path: &Path,
    source: &str,
    failure: Option<&ContractFailureDetail>,
) -> String {
    let Some(failure) = failure else {
        return String::new();
    };
    let span = failure.clause_span;
    let clause = source_text(source, span).unwrap_or_else(|| failure.clause_id.clone());
    let mut report = lines(
        failure.phase_text(),
        &clause,
        &failure.function_id,
        failure
            .arguments
            .iter()
            .map(|argument| (argument.name.as_str(), argument.value.as_str())),
    );
    report.push_str(&format!(
        "  source: {}:{}:{}\n",
        terminal_field(&path.to_string_lossy()),
        span.line,
        span.column
    ));
    report
}

#[cfg(test)]
mod tests {
    use super::{bounded, lines};

    #[test]
    fn long_text_is_cut_at_a_character_boundary() {
        assert_eq!(bounded("abc", 3), "abc");
        assert_eq!(bounded("aéb", 2), "a [3 bytes omitted]");
        assert_eq!(
            lines("requires", "x > 0", "app.f", std::iter::empty()),
            "  contract: requires x > 0 in app.f\n  arguments: none\n"
        );
    }
}
