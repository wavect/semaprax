//! `fmt` breaks a long line at its blocks.
//!
//! ```text
//! match r { Ok(a) => { if a == 0 { eprintln("zero"); return 1; } println(string_format("{}", 10 / a)); 0 }, Err(e) => { return 2; }, }
//!
//! match r {
//!     Ok(a) => {
//!         if a == 0 { eprintln("zero"); return 1; }
//!         println(string_format("{}", 10 / a));
//!         0
//!     },
//!     Err(e) => { return 2; },
//! }
//! ```
//!
//! The text of a program prints an `if`, a `match` and a block on one line,
//! whatever they hold. A line longer than [`WIDTH`] is broken at its outermost
//! blocks: every statement and every arm takes a line, and each is laid out by
//! the same rule, so what fits stays on one line and the text grows by the
//! blanks of the broken lines alone. A long line without a block breaks at the
//! elements of its list, each with a `,` behind it. A block inside parentheses
//! stays, and so does a line with a comment. What changes is a
//! function of the text alone; the caller still keeps the result only when a
//! parse of it prints the text it was made from.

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
pub(super) fn close_of(text: &str, open: usize) -> Option<usize> {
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
pub(super) fn blocks(line: &str) -> Vec<(usize, usize)> {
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
pub(super) fn pieces(content: &str) -> (Vec<&str>, bool) {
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

/// The bracket that closes the one at `open`.
fn closing(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut at = open;
    while at < bytes.len() {
        match bytes[at] {
            b'"' | b'\'' => at = after_literal(bytes, at),
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth = depth.checked_sub(1)?;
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

/// The elements of a list, from what stands between its brackets.
fn elements(content: &str) -> Vec<&str> {
    let bytes = content.as_bytes();
    let mut found = Vec::new();
    let mut depth = 0i64;
    let mut from = 0;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'"' | b'\'' => at = after_literal(bytes, at),
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                found.push(content[from..at].trim());
                from = at + 1;
            }
            _ => {}
        }
        at += 1;
    }
    found.push(content[from..].trim());
    found
}

/// The first list of `line` outside brackets, where it has two elements or
/// more: the places of its brackets and the elements.
fn list(line: &str) -> Option<(usize, usize, Vec<&str>)> {
    let bytes = line.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'"' | b'\'' => at = after_literal(bytes, at),
            b'(' | b'[' | b'{' => {
                let close = closing(bytes, at)?;
                // A `[` behind a name or a bracket reads an element.
                let indexes = at.checked_sub(1).is_some_and(|before| {
                    bytes[before].is_ascii_alphanumeric() || b"_)]".contains(&bytes[before])
                });
                if bytes[at] == b'[' && !indexes {
                    let found = elements(&line[at + 1..close]);
                    let listed = found.len() > 1 && found.iter().all(|element| !element.is_empty());
                    return listed.then_some((at, close, found));
                }
                at = close;
            }
            _ => {}
        }
        at += 1;
    }
    None
}

/// The lines of `line`, which begins after `indent`.
fn lay(line: &str, indent: &str, output: &mut Vec<String>) {
    let found = blocks(line);
    if indent.len() + line.len() <= WIDTH {
        output.push(format!("{indent}{line}"));
        return;
    }
    let deeper = format!("{indent}    ");
    if found.is_empty() {
        // A line without a block breaks at the elements of its list.
        match list(line) {
            Some((open, close, elements)) => {
                output.push(format!("{indent}{}", &line[..=open]));
                for element in elements {
                    lay(&format!("{element},"), &deeper, output);
                }
                output.push(format!("{indent}{}", &line[close..]));
            }
            None => output.push(format!("{indent}{line}")),
        }
        return;
    }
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
