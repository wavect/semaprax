//! `fmt` keeps the fields of `string_format` and `string_from_f64(x)`.
//!
//! ```text
//! string_format("{}", f64_fixed_text(x, 100.0))              string_format("{:.2}", x)
//! string_format("{}", { let _if1 = string_format("{}", n);   string_format("{:>6}", n)
//!     let _if2 = string_len_chars(_if1); … })
//! string_format("{}", { let _if1 = f64_fixed_text(x, 100.0);  string_format("{:>6.2}", x)
//!     let _if2 = string_len_chars(_if1); … })
//! f64_shortest_text(x)                                       string_from_f64(x)
//! ```
//!
//! The text of a program spells decimals as a call of the provided function
//! (`decimals`) and a width as the block that pads (`format_fields`). This reads
//! that call and the head of such a block, which names the width, and writes the
//! field back. It decides nothing: the caller keeps the shorter text only when a
//! parse of it prints the text it was made from.
//!
//! A field without a precision prints the shortest text. It needs a value whose
//! type the source spells, so the caller also tries the text with that call left
//! as it is.

use super::printed_lines::{whole, Cursor};

const OPEN: &str = "{ let ";
const FORMAT: &str = "string_format(";
/// A call with a literal template.
const CALL: &str = "string_format(\"";

/// Where the value that begins `text` ends: at one of `stops` outside every
/// bracket and literal, at the closing bracket of an outer level, or at the
/// end. `None` in a text of several lines or with an open literal.
fn end_at(text: &str, stops: &[u8]) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            quote @ (b'"' | b'\'') => {
                at += 1;
                while *bytes.get(at)? != quote {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth == 0 => return Some(at),
            b')' | b']' | b'}' => depth -= 1,
            b'\n' => return None,
            byte if depth == 0 && stops.contains(&byte) => return Some(at),
            _ => {}
        }
        at += 1;
    }
    (depth == 0).then_some(at)
}

/// The value and the number of decimals that `f64_fixed_text(value, 100.0)`
/// prints: the scale is a one and as many zeros.
fn decimals(text: &str) -> Option<(usize, &str)> {
    let (value, scale) = text
        .strip_prefix(super::decimals::FIXED)?
        .strip_prefix('(')?
        .strip_suffix(".0)")?
        .rsplit_once(", 1")?;
    let plain = whole(value) && scale.bytes().all(|byte| byte == b'0');
    plain.then_some((scale.len(), value))
}

/// The value of `f64_shortest_text(value)`.
fn shortest(text: &str) -> Option<&str> {
    text.strip_prefix(super::shortest::SHORTEST)?
        .strip_prefix('(')?
        .strip_suffix(')')
        .filter(|value| whole(value))
}

/// The precision and the value of a call that prints an `f64`. With `implied`,
/// a field without a precision stands for the shortest text.
fn float(text: &str, implied: bool) -> Option<(String, &str)> {
    if let Some((digits, value)) = decimals(text) {
        return Some((format!(".{digits}"), value));
    }
    shortest(text)
        .filter(|_| implied)
        .map(|value| (String::new(), value))
}

/// The field that formats one value, as `.2`, `>6`, `<8.2`, `-^9`, `05` or empty, and
/// that value.
fn field(text: &str, implied: bool) -> Option<(String, &str)> {
    if let Some(float) = float(text, implied) {
        return Some(float);
    }
    let mut cursor = Cursor { text, at: 0 };
    cursor.eat(OPEN)?;
    let first = cursor.name()?;
    cursor.eat(" = ")?;
    let value = cursor.value()?;
    cursor.eat("; let ")?;
    let second = cursor.name()?;
    let (digits, inner) = match float(value, implied) {
        Some(float) => float,
        None => (
            String::new(),
            value
                .strip_prefix("string_format(\"{}\", ")?
                .strip_suffix(')')
                .filter(|inner| whole(inner))?,
        ),
    };
    cursor.eat(&format!(" = string_len_chars({first}); "))?;
    let rest = &text[cursor.at..];
    let key = format!("if {second} < ");
    let size = &rest[rest.find(&key)? + key.len()..];
    let width = &size[..size.bytes().take_while(u8::is_ascii_digit).count()];
    if width.is_empty() || !size[width.len()..].starts_with(" {") {
        return None;
    }
    let middle = rest.strip_prefix("let ").is_some_and(|rest| {
        rest.split_once(" = ")
            .is_some_and(|(_, value)| value.starts_with(&key))
    });
    let kind = if middle {
        "^"
    } else if rest.starts_with("let ") {
        "0"
    } else if rest.starts_with("string_concat(string_slice(\"") {
        ">"
    } else if rest.starts_with(&format!("string_concat({first}, string_slice(\"")) {
        "<"
    } else {
        return None;
    };
    // The character that the padding repeats.
    const PADDING: &str = "string_slice(\"";
    let fill = rest[rest.find(PADDING)? + PADDING.len()..].chars().next()?;
    let fill = match (kind, fill) {
        ("0", _) | (_, ' ') => String::new(),
        _ => fill.to_string(),
    };
    Some((format!("{fill}{kind}{width}{digits}"), inner))
}

/// The `{}` of a template literal, quotes included, as byte ranges; `{{` and
/// `}}` are text.
pub(super) fn slots(template: &str) -> Option<Vec<(usize, usize)>> {
    let bytes = template.as_bytes();
    let mut found = Vec::new();
    let mut at = 1;
    while at + 1 < bytes.len() {
        match (bytes[at], bytes[at + 1]) {
            (b'\\', _) | (b'{', b'{') | (b'}', b'}') => at += 2,
            (b'{', _) => {
                let close = at + template[at..].find('}')?;
                found.push((at, close + 1));
                at = close + 1;
            }
            _ => at += 1,
        }
    }
    Some(found)
}

/// Where the argument that begins `text` ends. The `,` between the type
/// arguments of a call, `map_get_or<string, i64>(…)`, ends nothing.
fn argument_end(text: &str) -> Option<usize> {
    let mut end = end_at(text, b",;")?;
    while text.as_bytes().get(end) == Some(&b',') {
        let types = text[..end].rfind('<').is_some_and(|open| {
            let inside = &text[open + 1..end];
            !inside.starts_with(' ')
                && text[..open].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                && inside
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_, <>".contains(&b))
        });
        if !types {
            break;
        }
        end += 1 + end_at(&text[end + 1..], b",;")?;
    }
    Some(end)
}

/// The `string_format` call at `start` with its fields written back, and
/// where the call ends.
fn call_at(text: &str, start: usize, implied: bool) -> Option<(usize, String)> {
    let open = start + FORMAT.len();
    let bytes = text.as_bytes();
    let mut close = open + 1;
    while *bytes.get(close)? != b'"' {
        close += if bytes[close] == b'\\' { 2 } else { 1 };
    }
    let mut template = text[open..=close].to_owned();
    let places = slots(&template)?;
    let mut at = close + 1;
    let mut arguments = Vec::new();
    while text[at..].starts_with(", ") {
        at += 2;
        let end = at + argument_end(&text[at..])?;
        arguments.push(&text[at..end]);
        at = end;
    }
    if bytes.get(at) != Some(&b')') || arguments.len() != places.len() {
        return None;
    }
    let mut changed = false;
    // From the last place on, so the ranges before it stay where they are.
    for (index, (from, to)) in places.iter().enumerate().rev() {
        if &template[*from..*to] != "{}" {
            continue;
        }
        if let Some((spec, value)) = field(arguments[index], implied) {
            if !spec.is_empty() {
                template.replace_range(*from..*to, &format!("{{:{spec}}}"));
            }
            arguments[index] = value;
            changed = true;
        }
    }
    changed.then(|| {
        let mut call = format!("{FORMAT}{template}");
        for argument in &arguments {
            call.push_str(", ");
            call.push_str(argument);
        }
        call.push(')');
        (at + 1, call)
    })
}

/// `text` with each match of `open` that `replace` reads rewritten.
fn rewritten(
    text: &str,
    open: &str,
    replace: impl Fn(&str, usize) -> Option<(usize, String)>,
) -> Option<String> {
    let mut output = String::with_capacity(text.len());
    let mut copied = 0;
    let mut from = 0;
    while let Some(found) = text[from..].find(open) {
        let start = from + found;
        match replace(text, start) {
            Some((end, written)) => {
                output.push_str(&text[copied..start]);
                output.push_str(&written);
                copied = end;
                from = end;
            }
            None => from = start + open.len(),
        }
    }
    if copied == 0 {
        return None;
    }
    output.push_str(&text[copied..]);
    Some(output)
}

/// The shortest text that stands alone is `string_from_f64(value)`.
fn float_at(text: &str, start: usize) -> Option<(usize, String)> {
    if text[..start].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let open = start + super::shortest::SHORTEST.len() + 1;
    let end = open + end_at(text.get(open..)?, b"")? + 1;
    let value = shortest(text.get(start..end)?)?;
    Some((end, format!("string_from_f64({value})")))
}

/// `text` with the fields of `string_format` and `string_from_f64` where a
/// call or a block spells one, or `None` where none does.
pub(super) fn spelled(text: &str, implied: bool) -> Option<String> {
    let fields = rewritten(text, CALL, |text, start| call_at(text, start, implied));
    let floats = rewritten(
        fields.as_deref().unwrap_or(text),
        super::shortest::SHORTEST,
        float_at,
    );
    floats.or(fields)
}
