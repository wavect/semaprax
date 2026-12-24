//! `fmt` keeps the fields of `string_format` and `string_from_f64(x)`.
//!
//! ```text
//! string_format("{}", { let _if1 = x;                 string_format("{:.2}", x)
//!     let _if2 = f64_abs(_if1); … * 100.0 + 0.5); … })
//! string_format("{}", { let _if1 = string_format("{}", n);   string_format("{:>6}", n)
//!     let _if2 = string_len_chars(_if1); … })
//! { let _if1 = x; let _if2 = f64_abs(_if1); … * 1000000.0 + 0.5); … }   string_from_f64(x)
//! ```
//!
//! The text of a program spells a field as the block that computes it
//! (`format_fields`, `text_spellings`). This reads the head of such a block,
//! which names the field and its width, and writes the field back. It decides
//! nothing: the caller keeps the shorter text only when a parse of it prints
//! the text it was made from.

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

/// The field of the block that formats one value, as `.2`, `>6`, `<8` or
/// `05`, and that value.
fn field(block: &str) -> Option<(String, &str)> {
    let mut cursor = Cursor {
        text: block,
        at: 0,
    };
    cursor.eat(OPEN)?;
    let first = cursor.name()?;
    cursor.eat(" = ")?;
    let value = cursor.value()?;
    cursor.eat("; let ")?;
    let second = cursor.name()?;
    if cursor.eat(&format!(" = f64_abs({first}); let ")).is_some() {
        // Decimals: the scale is a one and as many zeros.
        let whole_part = cursor.name()?;
        cursor.eat(&format!(" = f64_floor({second}); let "))?;
        cursor.name()?;
        cursor.eat(&format!(" = f64_floor(({second} - {whole_part}) * 1"))?;
        let zeros = block[cursor.at..]
            .bytes()
            .take_while(|byte| *byte == b'0')
            .count();
        cursor.at += zeros;
        cursor.eat(".0 + 0.5);")?;
        return Some((format!(".{zeros}"), value));
    }
    let inner = value
        .strip_prefix("string_format(\"{}\", ")?
        .strip_suffix(')')?;
    if !whole(inner) {
        return None;
    }
    cursor.eat(&format!(" = string_len_chars({first}); "))?;
    let rest = &block[cursor.at..];
    let key = format!("if {second} < ");
    let digits = &rest[rest.find(&key)? + key.len()..];
    let width = &digits[..digits.bytes().take_while(u8::is_ascii_digit).count()];
    if width.is_empty() || !digits[width.len()..].starts_with(" {") {
        return None;
    }
    let kind = if rest.starts_with("let ") {
        "0"
    } else if rest.starts_with("string_concat(string_slice(\"") {
        ">"
    } else if rest.starts_with(&format!("string_concat({first}, string_slice(\"")) {
        "<"
    } else {
        return None;
    };
    Some((format!("{kind}{width}"), inner))
}

/// The `{}` of a template literal, quotes included, as byte ranges; `{{` and
/// `}}` are text.
fn slots(template: &str) -> Option<Vec<(usize, usize)>> {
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
fn call_at(text: &str, start: usize) -> Option<(usize, String)> {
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
        if &template[*from..*to] != "{}" || !arguments[index].starts_with(OPEN) {
            continue;
        }
        if let Some((spec, value)) = field(arguments[index]) {
            template.replace_range(*from..*to, &format!("{{:{spec}}}"));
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

/// A block of six decimals that stands alone is `string_from_f64(value)`.
fn float_at(text: &str, start: usize) -> Option<(usize, String)> {
    let end = start + 1 + end_at(&text[start + 1..], b"")?;
    if text.as_bytes().get(end) != Some(&b'}') {
        return None;
    }
    match field(&text[start..=end])? {
        (spec, value) if spec == ".6" => Some((end + 1, format!("string_from_f64({value})"))),
        _ => None,
    }
}

/// `text` with the fields of `string_format` and `string_from_f64` where a
/// block spells one, or `None` where no block does.
pub(super) fn spelled(text: &str) -> Option<String> {
    let fields = rewritten(text, CALL, call_at);
    let floats = rewritten(fields.as_deref().unwrap_or(text), OPEN, float_at);
    floats.or(fields)
}
