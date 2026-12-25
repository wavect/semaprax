//! `fmt` keeps `println("{x}")` and `println("{}", f(x))`.
//!
//! ```text
//! println(string_format("{} of {}", n, v.len()))       println("{n} of {}", v.len())
//! println(string_format("{:.2}", p.x))                 println("{p.x:.2}")
//! println(string_format("{}", string_from_str(name)))  println("{name}")
//! ```
//!
//! A line of a template takes the values itself (`parser/println.rs`), and a
//! name or a field of a name stands in the braces (`parser/captured.rs`). As
//! in `small_forms`, the caller keeps a place only when a parse of the result
//! prints the text it was made from: a text that the template takes is one
//! that the line would copy, so that call stays.

use super::printed_fields::slots;
use super::printed_lines::{end_of_literal, Cursor};
use super::small_forms::{apart, arguments, edit, is_name, scan, Edit};

/// A name, or a field of one: `x`, `p.x`, `row.0`.
fn is_path(text: &str) -> bool {
    let mut parts = text.split('.');
    parts
        .next()
        .is_some_and(|name| is_name(name) && !matches!(name, "true" | "false"))
        && parts.all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

/// The value that `argument` copies or spells as text, where a line does so
/// itself.
fn value(argument: &str) -> &str {
    for call in ["string_from_str(", "string_from_char("] {
        let inner = argument
            .strip_prefix(call)
            .and_then(|rest| rest.strip_suffix(')'));
        if let Some(name) = inner.filter(|name| is_name(name)) {
            return name;
        }
    }
    field_copy(argument).unwrap_or(argument)
}

/// The field in `{ let _if1 = string_as_str(p.x); string_from_str(_if1) }`,
/// also where the small forms before this one left `_if1` for the copy: a
/// line copies the view it is given.
fn field_copy(argument: &str) -> Option<&str> {
    let mut cursor = Cursor {
        text: argument,
        at: 0,
    };
    cursor.eat("{ let ")?;
    let name = cursor.name()?;
    cursor.eat(" = string_as_str(")?;
    let rest = &argument[cursor.at..];
    let field = &rest[..rest.find(')')?];
    let ends = [
        format!("); string_from_str({name}) }}"),
        format!("); {name} }}"),
    ];
    (is_path(field) && ends.iter().any(|end| rest[field.len()..] == *end)).then_some(field)
}

pub(super) fn lines(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    for name in ["println", "print", "eprintln", "eprint"] {
        let open = format!("{name}(string_format(");
        found.extend(scan(text, &open, true, |text, start| {
            let from = start + open.len();
            let rest = &text[from..];
            let close = rest.starts_with('"').then(|| end_of_literal(rest))??;
            if !rest[close..].starts_with(", ") {
                return None;
            }
            let (values, end) = arguments(text, from + close + 2)?;
            let mut template = rest[..close].to_owned();
            let places = slots(&template)?;
            if !text[end..].starts_with(')') || places.len() != values.len() {
                return None;
            }
            let values: Vec<&str> = values.into_iter().map(value).collect();
            // From the last place on, so the ranges before it stay.
            for ((open, _), value) in places.iter().zip(&values).rev() {
                if is_path(value) {
                    template.insert_str(open + 1, value);
                }
            }
            let mut call = format!("{name}({template}");
            for value in values.iter().filter(|value| !is_path(value)) {
                call.push_str(", ");
                call.push_str(value);
            }
            call.push(')');
            Some((end + 1, call))
        }));
    }
    apart(found)
}

#[cfg(test)]
mod tests {
    use super::super::small_forms::rewritten;
    use super::lines;

    #[test]
    fn a_line_takes_its_values_and_its_names() {
        for (text, expected) in [
            (
                "println(string_format(\"{}\", { let _if7 = string_as_str(row.item); _if7 }));",
                "println(\"{row.item}\");",
            ),
            (
                "println(string_format(\"{} \\\"{{{:.2}}}\\\" {}\", n, p.x, f(a, 1)));",
                "println(\"{n} \\\"{{{p.x:.2}}}\\\" {}\", f(a, 1));",
            ),
            (
                "eprint(string_format(\"{}{:>3}\", string_from_str(s), string_from_char(c)));",
                "eprint(\"{s}{c:>3}\");",
            ),
            (
                "print(string_format(\"{}\", { let _if1 = string_as_str(r.name); string_from_str(_if1) }));",
                "print(\"{r.name}\");",
            ),
            (
                "println(string_format(\"{} {}\", true, m.get_or(k, 0)));",
                "println(\"{} {}\", true, m.get_or(k, 0));",
            ),
        ] {
            assert_eq!(rewritten(text, &lines(text)), expected, "{text}");
        }
        for kept in [
            "println(string_format(\"{}\", n) + s);",
            "println(string_format(\"{{}}\"));",
            "let s = string_format(\"{}\", n);",
        ] {
            assert!(lines(kept).is_empty(), "{kept}");
        }
    }
}
