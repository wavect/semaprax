//! Human repair facts for a language failure: which clause of which function
//! was false and what the call's arguments were, or which expression failed
//! and what its operands were. The status line above these lines stays the
//! authority; nothing here selects an outcome or exit code.

use semaprax::ast::Span;
use semaprax::diagnostic::terminal_field;
use semaprax::interpreter::{FailureDetail, FaultSource, RuntimeFaultDetail};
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

/// The phase of a false loop invariant.
const LOOP_INVARIANT: &str = "invariant";

/// The two lines shared by single-file and Project reports.
pub(crate) fn lines<'a>(
    phase: &str,
    clause: &str,
    function: &str,
    arguments: impl Iterator<Item = (&'a str, &'a str)>,
) -> String {
    if let Some(check) = semaprax::ast::loop_invariants::check(function) {
        // A loop check: its clause, and when it was false.
        return format!(
            "  contract: {LOOP_INVARIANT} {} {} in {}\n",
            bounded(clause, MAX_TEXT_BYTES),
            check.step.text(),
            check.function
        );
    }
    // A false `forall` is a clause of the function that states it, and the
    // first argument is the index.
    let quantified = semaprax::ast::quantifiers::check(function);
    let (phase, function) = match &quantified {
        Some(check) => (check.phase, check.function),
        None => (phase, function),
    };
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

/// The lines that locate a failure other than a contract clause. `source` is
/// the declaring file and the expression.
pub(crate) fn fault_lines(
    function: &str,
    operands: Option<&str>,
    source: Option<(&str, &FaultSource)>,
) -> String {
    let mut report = match source {
        Some((_, located)) => format!(
            "  fault: {} in {function}\n",
            bounded(
                &terminal_field(&located.expression).to_string(),
                MAX_TEXT_BYTES
            )
        ),
        None => format!("  fault: in {function}\n"),
    };
    if let Some(operands) = operands {
        report.push_str(&format!(
            "  operands: {}\n",
            bounded(operands, MAX_TEXT_BYTES)
        ));
    }
    if let Some((path, located)) = source {
        report.push_str(&format!(
            "  source: {}:{}:{}\n",
            terminal_field(path),
            located.line,
            located.column
        ));
    }
    report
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

/// Detail for a single-file run, or nothing when no failure was recorded.
pub(crate) fn single_file(path: &Path, source: &str, failure: Option<&FailureDetail>) -> String {
    let path = path.to_string_lossy();
    placed(source, failure, &|line| (&*path, line))
}

/// [`single_file`] for a text that may join several files: `place` gives the
/// file of a line of `source` and the line there.
pub(crate) fn placed<'a>(
    source: &str,
    failure: Option<&FailureDetail>,
    place: &dyn Fn(usize) -> (&'a str, usize),
) -> String {
    let failure = match failure {
        Some(FailureDetail::Contract(failure)) => failure,
        Some(FailureDetail::Fault(fault)) => return placed_fault(source, fault, place),
        None => return String::new(),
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
    let (path, line) = place(span.line);
    report.push_str(&format!(
        "  source: {}:{line}:{}\n",
        terminal_field(path),
        span.column
    ));
    report
}

fn placed_fault<'a>(
    source: &str,
    fault: &RuntimeFaultDetail,
    place: &dyn Fn(usize) -> (&'a str, usize),
) -> String {
    let located = fault.locate(source).map(|located| {
        let (path, line) = place(located.line);
        (path, FaultSource { line, ..located })
    });
    fault_lines(
        &fault.function_id,
        fault.operands.as_deref(),
        located.as_ref().map(|(path, located)| (*path, located)),
    )
}

#[cfg(test)]
mod tests {
    use super::{bounded, fault_lines, lines, FaultSource};

    #[test]
    fn a_fault_without_a_known_expression_names_only_its_function() {
        assert_eq!(fault_lines("app.f", None, None), "  fault: in app.f\n");
        let located = FaultSource {
            line: 2,
            column: 3,
            expression: "x / y".to_owned(),
        };
        assert_eq!(
            fault_lines("app.f", Some("7 / 0"), Some(("a.spx", &located))),
            "  fault: x / y in app.f\n  operands: 7 / 0\n  source: a.spx:2:3\n"
        );
    }

    #[test]
    fn long_text_is_cut_at_a_character_boundary() {
        assert_eq!(bounded("abc", 3), "abc");
        assert_eq!(bounded("aéb", 2), "a [3 bytes omitted]");
        assert_eq!(
            lines("requires", "x > 0", "app.f", std::iter::empty()),
            "  contract: requires x > 0 in app.f\n  arguments: none\n"
        );
        let each = "quantifier:ensures:app.f#forall_1_at";
        assert_eq!(
            lines(
                "requires",
                "forall i in 0..n: i < 2",
                each,
                [("i", "2")].into_iter()
            ),
            "  contract: ensures forall i in 0..n: i < 2 in app.f\n  arguments: i = 2\n"
        );
    }
}
