//! `fmt` writes a quantifier back: the call and the two functions that the
//! parser made of `forall i in a..b: p` ([`crate::ast::quantifiers`]) are
//! that clause again, when a parse of the text with it prints the same
//! program (`left_out`). A list is written by its indexes, as it is checked.

use crate::ast::quantifiers::{named, AT, RESULT};

/// The name that `text` begins with, when a quantifier has it.
fn name_at(text: &str) -> Option<&str> {
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(text.len());
    named(&text[..end]).map(|_| &text[..end])
}

/// The arguments of the call whose `(` is the first byte of `text`, and the
/// length of the call's brackets.
fn arguments(text: &str) -> Option<(Vec<&str>, usize)> {
    let mut found = Vec::new();
    let (mut depth, mut start, mut quoted, mut escaped) = (0usize, 1usize, false, false);
    for (at, c) in text.char_indices() {
        if quoted {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    found.push(text[start..at].trim());
                    return Some((found, at + 1));
                }
            }
            ',' if depth == 1 => {
                found.push(text[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    None
}

/// The variable and the condition of each quantifier, by its name.
type Clauses<'t> = Vec<(&'t str, &'t str, String)>;

/// `text` with each call of a quantifier as its clause.
fn respelled(text: &str, clauses: &Clauses, depth: usize) -> Option<String> {
    if depth > 32 {
        return None;
    }
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let boundary = !output.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let called = name_at(rest).filter(|name| boundary && rest[name.len()..].starts_with('('));
        let clause = called.and_then(|name| clauses.iter().find(|(known, ..)| *known == name));
        let Some((name, variable, condition)) = clause else {
            let c = rest.chars().next()?;
            output.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        let (given, length) = arguments(&rest[name.len()..])?;
        let [low, high, ..] = given.as_slice() else {
            return None;
        };
        let word = named(name)?.0;
        let low = respelled(low, clauses, depth + 1)?;
        let high = respelled(high, clauses, depth + 1)?;
        let condition = respelled(condition, clauses, depth + 1)?;
        let clause = format!("{word} {variable} in {low}..{high}: {condition}");
        rest = &rest[name.len() + length..];
        // The condition runs to the end of its clause, which these end.
        let after = rest.trim_start();
        let last = after.is_empty() || after.starts_with(['{', ';', ')', ',']);
        if last && !output.ends_with('!') {
            output.push_str(&clause);
        } else {
            output.push('(');
            output.push_str(&clause);
            output.push(')');
        }
    }
    Some(output)
}

/// `text` with every quantifier written as its clause and without the
/// functions of the quantifiers, or nothing where it has none or one that
/// has another form than the parser gives it.
pub(super) fn spelled(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut kept: Vec<&str> = Vec::with_capacity(lines.len());
    let mut clauses: Clauses = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        let Some(name) = line.strip_prefix("fn ").and_then(name_at) else {
            kept.push(line);
            at += 1;
            continue;
        };
        let open = (at..lines.len()).find(|index| lines[*index] == "{")?;
        let close = (open..lines.len()).find(|index| lines[*index] == "}")?;
        if let Some(each) = name.strip_suffix(AT) {
            let header = &line["fn ".len() + name.len()..];
            let variable = header.strip_prefix('(')?.split(':').next()?.trim();
            let required: Vec<&str> = lines[at + 1..open]
                .iter()
                .filter_map(|line| line.trim().strip_prefix("requires "))
                .collect();
            let condition = match (required.as_slice(), &lines[open + 1..close]) {
                ([one], _) => one.trim(),
                ([], [one]) => one.trim(),
                _ => return None,
            };
            let condition = condition.replace(RESULT, "result");
            clauses.push((each, variable, condition));
        }
        // Its identity, which the parser gives it, and the empty line in
        // front of it go with the function.
        if kept
            .last()
            .is_some_and(|line| line.starts_with("@id(\"quantifier:"))
        {
            kept.pop();
        }
        if kept.last().is_some_and(|line| line.is_empty()) {
            kept.pop();
        }
        at = close + 1;
    }
    if clauses.is_empty() {
        return None;
    }
    let mut output = String::with_capacity(text.len());
    for line in kept {
        output.push_str(&respelled(line, &clauses, 0)?);
        output.push('\n');
    }
    Some(output)
}
