//! `fmt` writes back the forms that the text of a program spells with a
//! generated name.
//!
//! ```text
//! let _if1 = min_max(v); let low = _if1.first; let high = _if1.second;   let (low, high) = min_max(v);
//! let _if1 = m["a"] - 3; m = map_set<string, i64>(m, "a", _if1);         m["a"] = m["a"] - 3;
//! let _if1 = vec_field<Sale>(rows, i, "n") + 1;                          rows[i].n = vec_field<Sale>(rows, i, "n") + 1;
//!     rows = vec_update_field<Sale>(rows, i, _if1, "n");
//! let _if1 = f(x); let _if2 = match _if1 { Some(n) => 0, _ => 1, };      if let Some(n) = f(x) { Ok(n) } else { Err("bad") }
//!     if _if2 == 0 { Ok(match _if1 { Some(n) => n, _ => 0, }) } else { Err("bad") }
//! { let mut _if1 = "world"; let _if2 = env_len(); … string_concat(_if1, "") }   env_get_or("NAME", "world")
//! let _if1: Vec<string> = string_words(text); for word in _if1 {          for word in string_words(text) {
//! ```
//!
//! These are kinds of `small_forms`, which holds the rule: a kind names
//! places and decides nothing, and a place is kept only when a parse of the
//! result prints the text it was made from.

use super::printed_lines::Cursor;
use super::small_forms::{apart, edit, end_at, generic, rewritten, scan, Edit};

const LET: &str = "let _if";

/// The generated name that the `let` at `start` binds, its value, and where
/// its `;` stands.
fn bound(text: &str, start: usize) -> Option<(&str, &str, usize)> {
    let mut cursor = Cursor { text, at: start };
    cursor.eat("let ")?;
    let name = cursor.name().filter(|name| name.starts_with("_if"))?;
    cursor.eat(" = ")?;
    let rest = &text[cursor.at..];
    let length = end_at(rest, b";")?;
    (rest.as_bytes().get(length) == Some(&b';'))
        .then(|| (name, &rest[..length], cursor.at + length))
}

/// Behind the blanks at `at`.
fn after_blanks(text: &str, at: usize) -> usize {
    text.len() - text[at..].trim_start().len()
}

/// `let (a, b) = value;` for the record of a tuple and its fields.
pub(super) fn tuples(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    for (start, _) in text.match_indices(LET) {
        let Some((name, value, end)) = bound(text, start) else {
            continue;
        };
        let mut at = end + 1;
        let mut names = Vec::new();
        for field in ["first", "second", "third", "fourth"] {
            let mut cursor = Cursor {
                text,
                at: after_blanks(text, at),
            };
            let read = (|| {
                cursor.eat("let ")?;
                let item = cursor.name()?;
                cursor.eat(&format!(" = {name}.{field};"))?;
                Some((item, cursor.at))
            })();
            let Some((item, behind)) = read else {
                break;
            };
            names.push(item);
            at = behind;
        }
        if names.len() >= 2 {
            let written = format!("let ({}) = {value};", names.join(", "));
            found.push(edit(start, at, written));
        }
    }
    apart(found)
}

/// `m[k] = value;` for the value under a name and the `map_set` of it.
pub(super) fn map_writes(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    for (start, _) in text.match_indices(LET) {
        let Some((name, value, end)) = bound(text, start) else {
            continue;
        };
        let mut cursor = Cursor {
            text,
            at: after_blanks(text, end + 1),
        };
        let read = (|| {
            let map = cursor.name()?;
            cursor.eat(" = ")?;
            if !text[cursor.at..].starts_with("map_set<") {
                return None;
            }
            let (given, close) = generic(text, cursor.at, "map_set")?;
            let [first, key, element] = given[..] else {
                return None;
            };
            (first == map && element == name && text.as_bytes().get(close) == Some(&b';'))
                .then(|| (close, format!("{map}[{key}] = {value}")))
        })();
        if let Some((close, written)) = read {
            found.push(edit(start, close, written));
        }
    }
    apart(found)
}

/// `rows[i].count = value;` for the value under a name and the update of the
/// row with it (`row_writes` of the parser).
pub(super) fn row_writes(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    for (start, _) in text.match_indices(LET) {
        let Some((name, value, end)) = bound(text, start) else {
            continue;
        };
        let mut cursor = Cursor {
            text,
            at: after_blanks(text, end + 1),
        };
        let read = (|| {
            let rows = cursor.name()?;
            cursor.eat(" = ")?;
            if text[cursor.at..].starts_with("vec_replace<string>") {
                let (given, close) = generic(text, cursor.at, "vec_replace")?;
                let [first, index, element] = given[..] else {
                    return None;
                };
                return (first == rows
                    && element == name
                    && text.as_bytes().get(close) == Some(&b';'))
                .then(|| (close, format!("{rows}[{index}] = {value}")));
            }
            let owned = text[cursor.at..].starts_with("vec_update_field<");
            if !owned && !text[cursor.at..].starts_with("vec_set<") {
                return None;
            }
            let call = if owned { "vec_update_field" } else { "vec_set" };
            let (given, close) = generic(text, cursor.at, call)?;
            let (index, field, value) = match given[..] {
                [first, index, element, field] if owned && first == rows && element == name => {
                    (index, field.strip_prefix('"')?.strip_suffix('"')?, value)
                }
                [first, index, element] if !owned && first == rows && element == name => {
                    let copied = value.strip_prefix("vec_get<")?;
                    let (_, update) = copied.split_once(&format!(">({rows}, {index}) with {{ "))?;
                    let (field, value) = update.strip_suffix(" }")?.split_once(": ")?;
                    (index, field, value)
                }
                _ => return None,
            };
            (text.as_bytes().get(close) == Some(&b';'))
                .then(|| (close, format!("{rows}[{index}].{field} = {value}")))
        })();
        if let Some((close, written)) = read {
            found.push(edit(start, close, written));
        }
    }
    apart(found)
}

/// `text` with each `match subject { P => x, Q => y, }` as the value of the
/// arm of `wanted`.
fn unwrapped(text: &str, subject: &str, wanted: &str) -> String {
    let key = format!("match {subject} {{ ");
    let edits = scan(text, &key, true, |text, start| {
        let mut at = start + key.len();
        let mut value = None;
        for _ in 0..2 {
            let length = end_at(&text[at..], b",")?;
            let arm = &text[at..at + length];
            if !text[at + length..].starts_with(", ") {
                return None;
            }
            let of_wanted = arm
                .strip_prefix(wanted)
                .and_then(|rest| rest.strip_prefix(" => "));
            value = value.or(of_wanted);
            at += length + 2;
        }
        (text.as_bytes().get(at) == Some(&b'}')).then_some((at + 1, value?.to_owned()))
    });
    rewritten(text, &edits)
}

/// `if let P = x { … } else { … }` as a value, for the subject under a
/// name, the arm it took under another, and the `if` over that.
pub(super) fn valued_if_lets(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    for (start, _) in text.match_indices(LET) {
        let Some((name, subject, end)) = bound(text, start) else {
            continue;
        };
        let mut cursor = Cursor {
            text,
            at: after_blanks(text, end + 1),
        };
        let read = (|| {
            cursor.eat("let ")?;
            let flag = cursor.name().filter(|flag| flag.starts_with("_if"))?;
            cursor.eat(&format!(" = match {name} {{ "))?;
            let rest = &text[cursor.at..];
            let pattern = &rest[..rest.find(" => 0, ")?];
            cursor.at += pattern.len() + 7;
            let rest = &text[cursor.at..];
            let other_pattern = &rest[..rest.find(" => 1, };")?];
            cursor.at += other_pattern.len() + 9;
            if pattern.contains('\n') || other_pattern.contains('\n') {
                return None;
            }
            cursor.at = after_blanks(text, cursor.at);
            cursor.eat(&format!("if {flag} == 0 {{ "))?;
            let rest = &text[cursor.at..];
            let then = &rest[..end_at(rest, b"")?];
            cursor.at += then.len();
            cursor.eat("} else { ")?;
            let rest = &text[cursor.at..];
            let other = &rest[..end_at(rest, b"")?];
            cursor.at += other.len();
            cursor.eat("}")?;
            let then = unwrapped(then, name, pattern);
            let other = unwrapped(other, name, other_pattern);
            if [&then, &other]
                .iter()
                .any(|part| part.contains(name) || part.contains(flag))
            {
                return None;
            }
            let written = format!("if let {pattern} = {subject} {{ {then}}} else {{ {other}}}");
            Some((cursor.at, written))
        })();
        if let Some((close, written)) = read {
            found.push(edit(start, close, written));
        }
    }
    apart(found)
}

/// `env_get_or("NAME", default)` for the loop over the environment.
/// `let _if1: Vec<string> = string_words(text);` with `for word in _if1 {` on
/// the next line is `for word in string_words(text) {`: the loop over a value
/// that is not a name.
pub(super) fn loop_values(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let code = line.trim_start_matches(' ');
        let indent = line.len() - code.len();
        let read = (|| {
            let rest = code.strip_prefix("let _if")?.strip_suffix(";\n")?;
            // The other kinds come first, so the type may be gone.
            let (name, value) = rest.split_once(" = ")?;
            let number = name.split_once(": ").map_or(name, |(number, _)| number);
            if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            let next = &text[at..];
            let next = &next[..next.find('\n')?];
            let head = next.trim_start_matches(' ');
            if next.len() - head.len() != indent {
                return None;
            }
            let item = head
                .strip_prefix("for ")?
                .strip_suffix(&format!(" in _if{number} {{"))?;
            Some((at + next.len() - 2, format!("for {item} in {value}")))
        })();
        if let Some((to, written)) = read {
            found.push(edit(start + indent, to, written));
        }
    }
    found
}

/// Over one blank, or over the end of a line and the blanks of the next.
fn gap(cursor: &mut Cursor<'_>) -> Option<()> {
    let rest = &cursor.text[cursor.at..];
    let blanks = |text: &str| text.len() - text.trim_start_matches(' ').len();
    let over = match rest.strip_prefix('\n') {
        Some(line) => 1 + blanks(line),
        None => usize::from(rest.starts_with(' ')),
    };
    cursor.at += over;
    (over > 0).then_some(())
}

/// `[Dir::Up; n]` for the block that fills a list with one case
/// (`repeated_lists`), on one line or with a statement on each line.
pub(super) fn filled_cases(text: &str) -> Vec<Edit> {
    scan(text, "{", false, |text, start| {
        let mut cursor = Cursor {
            text,
            at: start + 1,
        };
        gap(&mut cursor)?;
        cursor.eat("let ")?;
        let value = cursor.name().filter(|name| name.starts_with("_if"))?;
        cursor.eat(" = ")?;
        let item = cursor.value()?;
        cursor.eat(";")?;
        gap(&mut cursor)?;
        cursor.eat("let ")?;
        let total = cursor.name()?;
        cursor.eat(" = ")?;
        let count = cursor.value()?;
        cursor.eat(";")?;
        gap(&mut cursor)?;
        cursor.eat("let mut ")?;
        let list = cursor.name()?;
        cursor.eat(" = vec_with_capacity<")?;
        let element = cursor.name()?;
        cursor.eat(&format!(">({total});"))?;
        gap(&mut cursor)?;
        cursor.eat("let mut ")?;
        let index = cursor.name()?;
        cursor.eat(" = 0usize;")?;
        gap(&mut cursor)?;
        cursor.eat(&format!("while {index} < {total} {{"))?;
        gap(&mut cursor)?;
        cursor.eat(&format!("{list} = vec_push<{element}>({list}, {value});"))?;
        gap(&mut cursor)?;
        cursor
            .eat(&format!("{index} = {index} + 1usize;"))
            .or_else(|| cursor.eat(&format!("{index} += 1usize;")))?;
        gap(&mut cursor)?;
        cursor.eat("0")?;
        gap(&mut cursor)?;
        cursor.eat("}")?;
        gap(&mut cursor)?;
        cursor.eat(list)?;
        gap(&mut cursor)?;
        cursor.eat("}")?;
        let count = super::first_forms::plain(count);
        Some((cursor.at, format!("[{item}; {count}]")))
    })
}

pub(super) fn environment(text: &str) -> Vec<Edit> {
    scan(text, "{ let mut _if", false, |text, start| {
        let mut cursor = Cursor { text, at: start };
        cursor.eat("{ let mut ")?;
        let found = cursor.name()?;
        cursor.eat(" = ")?;
        let rest = &text[cursor.at..];
        let default = &rest[..end_at(rest, b";")?];
        cursor.at += default.len();
        cursor.eat("; let ")?;
        let count = cursor.name()?;
        cursor.eat(" = env_len(); let mut ")?;
        let index = cursor.name()?;
        cursor.eat(&format!(" = 0usize; while {index} < {count} {{ let "))?;
        let key = cursor.name()?;
        cursor.eat(&format!(" = env_name_utf8({index}); if {key} == "))?;
        let _ = cursor.eat("str");
        let rest = &text.as_bytes()[cursor.at..];
        if rest.first() != Some(&b'"') {
            return None;
        }
        let mut close = 1;
        while *rest.get(close)? != b'"' {
            close += if rest[close] == b'\\' { 2 } else { 1 };
        }
        let wanted = &text[cursor.at..=cursor.at + close];
        cursor.at += wanted.len();
        cursor.eat(" { let ")?;
        let value = cursor.name()?;
        cursor.eat(&format!(
            " = env_value_utf8({index}); {found} = string_from_str({value}); }} {index} = {index} + 1usize; 0 }} string_concat({found}, \"\") }}"
        ))?;
        Some((cursor.at, format!("env_get_or({wanted}, {default})")))
    })
}
