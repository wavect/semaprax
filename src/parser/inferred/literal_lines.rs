//! `println("{x}")` prints the braces and the name, where other languages
//! print the value of `x`. A line that is one literal with such a field of a
//! name in scope is refused (`docs/PRINTLN-V1.md`).

use crate::ast::Span;
use crate::diagnostic::Diagnostic;

use super::Pass;

/// `{name}`, `{name:spec}`, `{name.field}` or `{name[…]}` in `text` at the `{`
/// at `open`: the name, the value, the specification with its `:`, and where
/// it ends.
fn field(text: &str, open: usize) -> Option<(&str, &str, &str, usize)> {
    let inner = &text[open + 1..];
    let close = inner.find(['{', '}'])?;
    if !inner[close..].starts_with('}') || text[..open].ends_with('{') {
        return None;
    }
    let inner = &inner[..close];
    let (value, spec) = inner.split_at(inner.find(':').unwrap_or(inner.len()));
    let end = value
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(value.len());
    let name = &value[..end];
    let named = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    let path = value[end..].is_empty() || value[end..].starts_with(['.', '[']);
    let tight = |part: &str| !part.contains(char::is_whitespace);
    // `{name: 1}` is text such as JSON.
    let formats = spec.is_empty() || spec.len() > 1 && tight(spec) && !spec.contains(['"', ',']);
    (named && path && tight(value) && formats).then_some((name, value, spec, open + close + 2))
}

impl Pass<'_> {
    pub(super) fn literal_line(&mut self, text: &str, span: Span) {
        let Some(call) = self.parser.strings.lines.get(&span.start).copied() else {
            return;
        };
        let text = if call.ends_with("ln") {
            text.strip_suffix('\n').unwrap_or(text)
        } else {
            text
        };
        let (mut template, mut values, mut at) = (String::new(), Vec::new(), 0);
        let mut shown = None;
        while let Some(next) = text[at..].chars().next() {
            let found = (next == '{')
                .then(|| field(text, at))
                .flatten()
                .filter(|(name, ..)| self.scope.get(name).is_some());
            if let Some((_, value, spec, end)) = found {
                shown.get_or_insert_with(|| text[at..end].to_owned());
                template.push_str(&format!("{{{spec}}}"));
                values.push(value);
                at = end;
                continue;
            }
            template.push(next);
            if matches!(next, '{' | '}') {
                template.push(next);
            }
            at += next.len_utf8();
        }
        let (Some(shown), None) = (shown, &self.refused) else {
            return;
        };
        let written = if template.len() > 80 {
            format!("{call}(\"… {{}} …\", {})", values.join(", "))
        } else {
            format!("{call}({template:?}, {})", values.join(", "))
        };
        self.refused = Some(
            Diagnostic::error(
                "SPX-T204",
                format!("`{shown}` in a text does not read the name; it would print as written"),
                span,
            )
            .with_help(format!(
                "a field takes a value of the call: `{written}`; to print the braces themselves, \
                 pass them as a value: `{call}(\"{{}}\", {shown:?})`"
            )),
        );
    }
}
