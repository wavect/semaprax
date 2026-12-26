//! `fmt` keeps a text that is read, `parts[1]`, `n as f64` and `v.sort()`.
//!
//! ```text
//! println(string_from_str(line));                      println(line);
//! string_to_i64(string_from_str(vec_str_at(parts, 1usize)))   string_to_i64(parts[1])
//! str_len_bytes(word)   str_contains(line, pattern)    string_len(word)   line.contains(pattern)
//! f64_from_i64(total) / f64_from_i64(i64_from_usize(v.len()))   total as f64 / v.len() as f64
//! field <= i64_from_usize(parts.len())                 field <= parts.len()
//! lines = vec_sort_owned<string>(lines);               lines.sort();
//! { let _if4 = "x"; str_contains(line, _if4) }         line.contains("x")
//! ```
//!
//! These are kinds of `small_forms`, which holds the rule: a kind names
//! places and decides nothing, and a place is kept only when a parse of the
//! result prints the text it was made from. No kind here knows a type: where
//! a text is owned and not read, or a number is written between two types,
//! the parse says so and the place stays as it is.

use super::small_forms::{
    apart, arguments, assigned, edit, end_at, generic, is_name, is_word, scan, starts, top_words,
    Edit,
};

/// `e("x")` for `{ let _if1 = "x"; e(_if1) }`: a literal in the one place of
/// the generated name it was given.
pub(super) fn named_literals(text: &str) -> Vec<Edit> {
    const OPEN: &str = "{ let ";
    let found = scan(text, "{ let _if", false, |text, start| {
        let rest = &text[start + OPEN.len()..];
        let (name, rest) = rest.split_once(" = ")?;
        let (literal, rest) = rest.split_at(end_at(rest, b";")?);
        let quoted = literal.len() > 1 && literal.starts_with('"') && literal.ends_with('"');
        let rest = rest.strip_prefix("; ")?;
        let length = end_at(rest, b";")?;
        let value = rest[..length].strip_suffix(' ')?;
        let places: Vec<usize> = value
            .match_indices(name)
            .map(|(at, _)| at)
            .filter(|at| {
                let before = at.checked_sub(1).map(|at| value.as_bytes()[at]);
                let after = value.as_bytes().get(at + name.len()).copied();
                !before.is_some_and(is_word) && !after.is_some_and(is_word)
            })
            .collect();
        let &[at] = places.as_slice() else {
            return None;
        };
        let fits = quoted && is_name(name) && top_words(literal).len() == 1;
        let closes = rest.as_bytes().get(length) == Some(&b'}');
        let end = text.len() - rest.len() + length + 1;
        let written = format!("{}{literal}{}", &value[..at], &value[at + name.len()..]);
        (fits && closes).then_some((end, written))
    });
    apart(found)
}

/// The one argument of every `call` in its place; `call` ends in `(`.
fn unwrapped(text: &str, call: &str) -> Vec<Edit> {
    scan(text, call, true, |text, start| {
        let (given, end) = arguments(text, start + call.len())?;
        match given[..] {
            [one] if !one.is_empty() => Some((end, one.to_owned())),
            _ => None,
        }
    })
}

/// `line` for `string_from_str(line)`. The copy of a `string` name,
/// `string_from_str(string_as_str(name))`, keeps its call: a name that is
/// given away and read again is read back as that copy
/// (`docs/STRING-PLUS-V1.md`), and `fmt` writes the copy where one is made.
/// This kind stands before `views` for that, which then leaves
/// `string_from_str(name)`.
pub(super) fn owned_texts(text: &str) -> Vec<Edit> {
    const CALL: &str = "string_from_str(";
    scan(text, CALL, true, |text, start| {
        let (given, end) = arguments(text, start + CALL.len())?;
        let [one] = given[..] else {
            return None;
        };
        let copied = one
            .strip_prefix("string_as_str(")
            .and_then(|rest| rest.strip_suffix(')'))
            .is_some_and(is_name);
        (!one.is_empty() && !copied).then(|| (end, one.to_owned()))
    })
}

/// `v.len()` for `i64_from_usize(v.len())`.
pub(super) fn signed_sizes(text: &str) -> Vec<Edit> {
    unwrapped(text, "i64_from_usize(")
}

/// `first.second(third)` or `first[second]` for `call(first, second)`.
fn paired(text: &str, call: &str, open: &str, close: &str) -> Vec<Edit> {
    scan(text, call, true, |text, start| {
        let (given, end) = arguments(text, start + call.len())?;
        let [first, second] = given[..] else {
            return None;
        };
        is_name(first).then(|| (end, format!("{first}{open}{second}{close}")))
    })
}

/// `parts[i]` for `vec_str_at(parts, i)`.
pub(super) fn text_elements(text: &str) -> Vec<Edit> {
    paired(text, "vec_str_at(", "[", "]")
}

/// `line.contains(pattern)` for `str_contains(line, pattern)`.
pub(super) fn text_holds(text: &str) -> Vec<Edit> {
    paired(text, "str_contains(", ".contains(", ")")
}

/// `string_len(word)` for `str_len_bytes(word)`.
pub(super) fn text_lengths(text: &str) -> Vec<Edit> {
    const CALL: &str = "str_len_bytes(";
    scan(text, CALL, true, |_, start| {
        Some((start + CALL.len(), "string_len(".to_owned()))
    })
}

/// `v[1]` for `v[1usize]`, and `v[n - 1]` for `v[usize_from_i64(n - 1)]`.
pub(super) fn plain_indexes(text: &str) -> Vec<Edit> {
    const CAST: &str = "usize_from_i64(";
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    for (open, _) in text.match_indices('[') {
        let from = open + 1;
        let indexes = open.checked_sub(1).is_some_and(|at| is_word(bytes[at]));
        let Some(length) = end_at(&text[from..], b"").filter(|_| indexes) else {
            continue;
        };
        if bytes.get(from + length) != Some(&b']') {
            continue;
        }
        let inside = &text[from..from + length];
        let digits = inside.strip_suffix("usize").filter(|digits| {
            !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
        });
        let plain = digits.or_else(|| {
            let (given, end) = arguments(inside, inside.strip_prefix(CAST).map(|_| CAST.len())?)?;
            match given[..] {
                [one] if end == inside.len() => Some(one),
                _ => None,
            }
        });
        if let Some(plain) = plain {
            found.push(edit(from, from + length, plain.to_owned()));
        }
    }
    apart(found)
}

/// `n as f64` for `f64_from_i64(n)`, and `v.len() as f64` where the number
/// is a size.
pub(super) fn floats(text: &str) -> Vec<Edit> {
    const CALL: &str = "f64_from_i64(";
    const SIZE: &str = "i64_from_usize(";
    scan(text, CALL, true, |text, start| {
        let (given, end) = arguments(text, start + CALL.len())?;
        let [mut value] = given[..] else {
            return None;
        };
        if value.starts_with(SIZE) {
            if let Some((sized, close)) = arguments(value, SIZE.len()) {
                if let ([one], true) = (&sized[..], close == value.len()) {
                    value = *one;
                }
            }
        }
        let begins = value.bytes().next().is_some_and(is_word);
        (begins && top_words(value).len() == 1).then(|| (end, format!("{value} as f64")))
    })
}

/// `lines.sort();` for `lines = vec_sort_owned<string>(lines);`.
pub(super) fn sorts(text: &str) -> Vec<Edit> {
    const CALL: &str = "vec_sort_owned";
    let mut found = Vec::new();
    for start in starts(text) {
        let Some((list, value)) = assigned(text, start).filter(|(list, _)| is_name(list)) else {
            continue;
        };
        if !text[value..].starts_with("vec_sort_owned<") {
            continue;
        }
        let Some((given, end)) = generic(text, value, CALL) else {
            continue;
        };
        if given[..] == [list] && text.as_bytes().get(end) == Some(&b';') {
            found.push(edit(start, end, format!("{list}.sort()")));
        }
    }
    apart(found)
}
