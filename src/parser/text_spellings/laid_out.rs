//! `fmt` gives a block of statements its own lines.
//!
//! ```text
//! if n == 1 { break; }                        if n == 1 {
//!                                                 break;
//!                                             }
//! match r { Ok(a) => { f(a); 0 }, Err(e) => { return 2; }, }
//!                                             match r {
//!                                                 Ok(a) => {
//!                                                     f(a);
//!                                                     0
//!                                                 },
//!                                                 Err(e) => {
//!                                                     return 2;
//!                                                 },
//!                                             }
//! if a < b { a } else { b }                   stays, as does a `match` of values
//! ```
//!
//! The text of a program prints an `if`, a `match` and a block on one line,
//! whatever they hold. This breaks a line at its outermost blocks when one of
//! them, or a block inside, holds a statement, or when the line is longer than
//! [`WIDTH`]; then every statement and every arm takes a line, and each is
//! laid out by the same rule. A block inside parentheses stays, and so does a
//! line with a comment. Only blanks change, and what changes is a function of
//! the text alone; the caller still keeps the result only when a parse of it
//! prints the text it was made from.

/// A line longer than this is broken at its blocks.
const WIDTH: usize = 100;

/// Behind the literal whose quote stands at `at`.
fn after_literal(bytes: &[u8], mut at: usize) -> usize {
    let quote = bytes[at];
    at += 1;
    while at < bytes.len() && bytes[at] != quote {
        at += if bytes[at] == b'\\' { 2 } else { 1 };
    }
    at
}

/// The `}` of the `{` at `open`.
fn close_of(text: &str, open: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut at = open;
    while at < bytes.len() {
        match bytes[at] {
            b'"' | b'\'' => at = after_literal(bytes, at),
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
        at += 1;
    }
    None
}

/// Whether the `{` at `open` follows a name with a capital: a record, a
/// variant or a pattern of one, which is no block of code.
fn names_a_type(text: &str, open: usize) -> bool {
    let before = text[..open].trim_end();
    let word = before
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(before, |at| &before[at + 1..]);
    word.starts_with(|c: char| c.is_ascii_uppercase())
}

/// The outermost blocks of code of `line` outside parentheses, as the places
/// of their braces.
fn blocks(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut found = Vec::new();
    let mut round = 0i64;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'"' | b'\'' => at = after_literal(bytes, at),
            b'(' | b'[' => round += 1,
            b')' | b']' => round -= 1,
            b'{' => {
                let Some(close) = close_of(line, at) else {
                    return found;
                };
                let empty = line[at + 1..close].trim().is_empty();
                if round == 0 && !empty && !names_a_type(line, at) {
                    found.push((at, close));
                }
                at = close;
            }
            _ => {}
        }
        at += 1;
    }
    found
}

/// The statements of a block, or the arms of a `match`, and whether they are
/// arms.
fn pieces(content: &str) -> (Vec<&str>, bool) {
    let bytes = content.as_bytes();
    let mut ends: Vec<(u8, usize)> = Vec::new();
    let mut arms = false;
    let mut depth = 0i64;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'"' | b'\'' => at = after_literal(bytes, at),
            b'(' | b'[' | b'{' => depth += 1,
            close @ (b')' | b']' | b'}') => {
                depth -= 1;
                if depth == 0 && close == b'}' {
                    ends.push((b'}', at));
                }
            }
            mark @ (b';' | b',') if depth == 0 => ends.push((mark, at)),
            b'=' if depth == 0 && bytes.get(at + 1) == Some(&b'>') => arms = true,
            _ => {}
        }
        at += 1;
    }
    let mut found = Vec::new();
    let mut from = 0;
    for (mark, at) in ends {
        let ends_one = match mark {
            b',' => arms,
            b';' => !arms,
            // A block ends a statement when another one begins behind it.
            _ => !arms && begins_statement(content[at + 1..].trim_start()),
        };
        if ends_one {
            found.push(content[from..=at].trim());
            from = at + 1;
        }
    }
    if !content[from..].trim().is_empty() {
        found.push(content[from..].trim());
    }
    (found, arms)
}

fn begins_statement(rest: &str) -> bool {
    let Some(first) = rest.bytes().next() else {
        return false;
    };
    let begins = first.is_ascii_alphanumeric() || b"_{\"'-!".contains(&first);
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let goes_on = rest.starts_with("else") && !rest.as_bytes().get(4).copied().is_some_and(word);
    begins && !goes_on
}

/// Whether a block of `line`, or a block inside one, holds a statement.
fn holds_statements(line: &str) -> bool {
    blocks(line).into_iter().any(|(open, close)| {
        let content = &line[open + 1..close];
        let (parts, arms) = pieces(content);
        (!arms && (parts.len() > 1 || content.trim_end().ends_with(';')))
            || parts.into_iter().any(holds_statements)
    })
}

/// The lines of `line`, which begins after `indent`.
fn lay(line: &str, indent: &str, output: &mut Vec<String>) {
    let found = blocks(line);
    if found.is_empty() || !(indent.len() + line.len() > WIDTH || holds_statements(line)) {
        output.push(format!("{indent}{line}"));
        return;
    }
    let deeper = format!("{indent}    ");
    let mut at = 0;
    for (open, close) in found {
        output.push(format!("{indent}{}", line[at..=open].trim()));
        for part in pieces(&line[open + 1..close]).0 {
            lay(part, &deeper, output);
        }
        at = close;
    }
    output.push(format!("{indent}{}", line[at..].trim()));
}

/// `text` with its blocks of statements on lines of their own, or `None`
/// where every line stays.
pub(super) fn spelled(text: &str) -> Option<String> {
    let mut output = Vec::new();
    for line in text.split('\n') {
        let written = line.trim();
        if written.is_empty() || written.contains("//") {
            output.push(line.to_owned());
        } else {
            lay(
                written,
                &line[..line.len() - line.trim_start().len()],
                &mut output,
            );
        }
    }
    let laid = output.join("\n");
    (laid != text).then_some(laid)
}
