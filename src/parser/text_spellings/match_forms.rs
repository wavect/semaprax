//! `fmt` keeps the `match` that gives a variant, the `match` that assigns, an
//! arm that is one write, and the statement `match` without a `;`.
//!
//! ```text
//! let _if1 = parse(text);                              match parse(text) { Some(n) => Ok(n), None => Err("bad"), }
//! let _if2 = match _if1 { Some(n) => 0, None => 1, };
//! if _if2 == 0 { Ok(match _if1 { Some(n) => n, None => 0, }) } else { Err(match _if1 { None => "bad", Some(n) => "", }) }
//!
//! match parse(count) { Some(n) => { limit = n; 0 }, None => { eprintln("bad"); return 2; }, };
//!                                    limit = match parse(count) { Some(n) => n, None => { eprintln("bad"); return 2; }, };
//! match r { Some(n) => { total += n; }, None => { bad += 1; }, };
//!                                    match r { Some(n) => total += n, None => bad += 1, }
//! ```
//!
//! These are kinds of `small_forms`, which holds the rule: a kind names
//! places and decides nothing, and a place is kept only when a parse of the
//! result prints the text it was made from.

use super::laid_out::{blocks, close_of, pieces};
use super::method_forms::{arm, block};
use super::small_forms::{apart, edit, is_name, is_word, starts, Edit};

/// The `match` that begins a statement at `start`: the places of its braces
/// in the rest of its line, its arms, and that rest.
fn statement(text: &str, start: usize) -> Option<(usize, usize, Vec<&str>, &str)> {
    let rest = &text[start..];
    let rest = &rest[..rest.find('\n').unwrap_or(rest.len())];
    let found = blocks(rest);
    let &(open, close) = found.first().filter(|_| rest.starts_with("match "))?;
    let (arms, are_arms) = pieces(&rest[open + 1..close]);
    are_arms.then_some((open, close, arms, rest))
}

/// Whether `name` stands in `text` as a whole word; the letter of an escape
/// such as `\\n` is none.
pub(super) fn names(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(at, _)| {
        let before = at.checked_sub(1).map(|at| text.as_bytes()[at]);
        let after = text.as_bytes().get(at + name.len()).copied();
        !before.is_some_and(|byte| is_word(byte) || byte == b'\\') && !after.is_some_and(is_word)
    })
}

/// `branch` with the value that its `match` on `subject` has under `pattern`
/// in the place of that `match`; `subject` stands nowhere else in it.
fn selected(branch: &str, subject: &str, pattern: &str) -> Option<String> {
    let key = format!("match {subject} {{");
    let mut written = branch.to_owned();
    if let Some(at) = branch.find(&key) {
        let inside = at + key.len();
        if branch[inside..].contains(&key) {
            return None;
        }
        let close = close_of(branch, inside - 1)?;
        let (arms, _) = pieces(&branch[inside..close]);
        let (_, value) = arms
            .iter()
            .filter_map(|whole| arm(whole))
            .find(|(known, _)| *known == pattern)?;
        written = format!("{}{value}{}", &branch[..at], &branch[close + 1..]);
    }
    (!names(&written, subject)).then_some(written)
}

/// Whether `name` is a name that the parser made.
fn generated(name: &str) -> bool {
    name.strip_prefix("_if").is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit())
    })
}

/// The `match` of three lines: the subject under a name, the number of its
/// variant, and the `if` on that number whose branches read the subject.
fn variant_match(first: &str, second: &str, third: &str) -> Option<String> {
    let (subject_name, subject) = first
        .strip_prefix("let ")?
        .strip_suffix(';')?
        .split_once(" = ")?;
    let (number, arms) = second
        .strip_prefix("let ")?
        .strip_suffix(" => 1, };")?
        .split_once(" = ")?;
    let arms = arms.strip_prefix("match ")?.strip_prefix(subject_name)?;
    let (one, other) = arms.strip_prefix(" { ")?.split_once(" => 0, ")?;
    let found = blocks(third);
    let &[(open, close), (next, end)] = found.as_slice() else {
        return None;
    };
    let shaped = third[..open] == format!("if {number} == 0 ")
        && &third[close..=next] == "} else {"
        && end + 1 == third.len();
    if !shaped || !generated(subject_name) || !generated(number) {
        return None;
    }
    let first_value = selected(third[open + 1..close].trim(), subject_name, one)?;
    let second_value = selected(third[next + 1..end].trim(), subject_name, other)?;
    Some(format!(
        "match {subject} {{ {one} => {first_value}, {other} => {second_value}, }}"
    ))
}

/// The `match` whose arms give a variant each, for the three lines that the
/// parser makes of it.
pub(super) fn variant_matches(text: &str) -> Vec<Edit> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut found = Vec::new();
    let mut at = 0;
    for (index, line) in lines.iter().enumerate() {
        let start = at;
        at += line.len() + 1;
        let (Some(second), Some(third)) = (lines.get(index + 1), lines.get(index + 2)) else {
            continue;
        };
        let indent = line.len() - line.trim_start_matches(' ').len();
        let (Some(second_line), Some(third_line)) = (
            second.strip_prefix(&line[..indent]),
            third.strip_prefix(&line[..indent]),
        ) else {
            continue;
        };
        if let Some(written) = variant_match(&line[indent..], second_line, third_line) {
            let end = start + line.len() + second.len() + third.len() + 2;
            found.push(edit(start + indent, end, written));
        }
    }
    apart(found)
}

/// `name = match h { p => v, q => { …; return x; }, };` for the arms of
/// `head` that write `name` and give `0`, and the arms that leave.
fn assigned(head: &str, arms: &[&str]) -> Option<String> {
    let mut name = None;
    let mut written = Vec::new();
    for whole in arms {
        let (pattern, body) = arm(whole)?;
        let statements = block(body)?;
        let last = statements.last()?;
        if last.starts_with("return ") || *last == "break;" || *last == "continue;" {
            written.push((*whole).to_owned());
            continue;
        }
        let &[write, "0"] = statements.as_slice() else {
            return None;
        };
        let (target, value) = write.strip_suffix(';')?.split_once(" = ")?;
        if !is_name(target) || name.is_some_and(|known| known != target) {
            return None;
        }
        name = Some(target);
        written.push(format!("{pattern} => {value},"));
    }
    Some(format!("{} = {head} {} }};", name?, written.join(" ")))
}

/// The assignment of a `match`, for the statement `match` whose arms write
/// one name or leave.
pub(super) fn assigned_matches(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    for start in starts(text) {
        let Some((open, close, arms, rest)) = statement(text, start) else {
            continue;
        };
        if rest.as_bytes().get(close + 1) != Some(&b';') {
            continue;
        }
        if let Some(written) = assigned(&rest[..=open], &arms) {
            found.push(edit(start, start + close + 2, written));
        }
    }
    apart(found)
}

/// `p => x += 1,` for `p => { x += 1; },`.
pub(super) fn bare_arms(text: &str) -> Vec<Edit> {
    const OPEN: &str = " => { ";
    const CLOSE: &str = "; },";
    const WRITES: [&str; 6] = [" = ", " += ", " -= ", " *= ", " /= ", " %= "];
    let mut found = Vec::new();
    for (at, _) in text.match_indices(OPEN) {
        let from = at + OPEN.len();
        let rest = &text[from..];
        let Some(length) = rest.find(|byte: char| matches!(byte, '{' | '}' | ';' | '\n')) else {
            continue;
        };
        let write = &rest[..length];
        if rest[length..].starts_with(CLOSE) && WRITES.iter().any(|sign| write.contains(*sign)) {
            let end = from + length + CLOSE.len();
            found.push(edit(at + " => ".len(), end, format!("{write},")));
        }
    }
    apart(found)
}

/// The statement `match` without the `;` behind it.
pub(super) fn match_ends(text: &str) -> Vec<Edit> {
    let found = starts(text)
        .into_iter()
        .filter_map(|start| {
            let (_, close, _, rest) = statement(text, start)?;
            let ends = rest.as_bytes().get(close + 1) == Some(&b';');
            ends.then(|| edit(start + close + 1, start + close + 2, String::new()))
        })
        .collect();
    apart(found)
}
