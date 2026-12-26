//! `fmt` keeps `println(text)` and `eprintln(text)`, and `print(text)` and
//! `eprint(text)`, which are the same block without the newline.
//!
//! ```text
//! { let _if1 = string_concat(tag(str"x"), "\n");      println(tag("x"))
//!   let _if2 = string_as_str(_if1);
//!   stdout_append(str_as_bytes(_if2)) }
//! ```
//!
//! The text of a program spells each line as the write it means
//! (`parser/println.rs`). This reads that text and puts the call back where
//! the block has one of the shapes `println` makes. It decides nothing: the
//! caller keeps the shorter text only when a parse of it prints the text it
//! was made from.

/// A reader of one line of program text.
pub(super) struct Cursor<'a> {
    pub(super) text: &'a str,
    pub(super) at: usize,
}

impl<'a> Cursor<'a> {
    pub(super) fn eat(&mut self, expected: &str) -> Option<()> {
        self.text[self.at..]
            .starts_with(expected)
            .then(|| self.at += expected.len())
    }

    pub(super) fn name(&mut self) -> Option<&'a str> {
        let text: &'a str = self.text;
        let rest = &text[self.at..];
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        self.at += end;
        (end > 0).then(|| &rest[..end])
    }

    /// The value of a `let`, up to its `;`.
    pub(super) fn value(&mut self) -> Option<&'a str> {
        let text: &'a str = self.text;
        let rest = &text[self.at..];
        let end = balanced_end(rest)?;
        (rest.as_bytes().get(end) == Some(&b';')).then(|| {
            self.at += end;
            &rest[..end]
        })
    }
}

/// Where the brackets and literals that `text` opens are all closed and a `;`
/// or a closing bracket of an outer level stands, or the end of the text.
/// `None` in a text of several lines or with an open literal.
pub(super) fn balanced_end(text: &str) -> Option<usize> {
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
            b';' if depth == 0 => return Some(at),
            b'\n' => return None,
            _ => {}
        }
        at += 1;
    }
    (depth == 0).then_some(at)
}

pub(super) fn whole(text: &str) -> bool {
    balanced_end(text) == Some(text.len())
}

/// Where the literal that begins `text` ends.
pub(super) fn end_of_literal(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = 1;
    while *bytes.get(at)? != b'"' {
        at += if bytes[at] == b'\\' { 2 } else { 1 };
    }
    Some(at + 1)
}

/// The argument of the `println` whose line is the value `line`; with `named`,
/// the copy of a name is the name.
fn line_argument(line: &str, named: bool) -> Option<String> {
    if line.starts_with('"') {
        // One literal that ends with the newline `println` adds.
        let literal = line.strip_suffix("\\n\"")?;
        let closed = format!("{literal}\"");
        return (whole(&closed) && !literal.ends_with('\\')).then_some(closed);
    }
    let text = line
        .strip_prefix("string_concat(")?
        .strip_suffix(", \"\\n\")")?;
    if !whole(text) {
        return None;
    }
    // A name is copied, and `println(name)` spells that copy.
    let name = text
        .strip_prefix("string_from_str(string_as_str(")
        .and_then(|rest| rest.strip_suffix("))"))
        .filter(|name| named && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
    Some(name.unwrap_or(text).to_owned())
}

/// The call that the block at `start` spells, and where the block ends.
fn call_at(text: &str, start: usize, named: bool) -> Option<(usize, String)> {
    let mut cursor = Cursor { text, at: start };
    cursor.eat("{ let ")?;
    let first = cursor.name()?;
    cursor.eat(" = ")?;
    let first_value = cursor.value()?;
    cursor.eat("; let ")?;
    let second = cursor.name()?;
    cursor.eat(" = ")?;
    let second_value = cursor.value()?;
    cursor.eat("; ")?;
    let mut newline = true;
    let (argument, view) = if second_value == format!("string_as_str({first})") {
        // Without the newline it is the text itself: `print(text)`. Only the
        // names that the parser mints are read so, which leaves a block that
        // a person wrote as it is.
        let minted = first.starts_with("_if") && second.starts_with("_if");
        let argument = line_argument(first_value, named).or_else(|| {
            newline = false;
            let name = first_value
                .strip_prefix("string_from_str(string_as_str(")
                .and_then(|rest| rest.strip_suffix("))"))
                .filter(|name| {
                    named && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                });
            (minted && whole(first_value)).then(|| name.unwrap_or(first_value).to_owned())
        })?;
        (argument, second)
    } else if second_value == format!("string_concat(string_from_str({first}), \"\\n\")") {
        // A computed view was given a name first.
        cursor.eat("let ")?;
        let view = cursor.name()?;
        cursor.eat(&format!(" = string_as_str({second}); "))?;
        (whole(first_value).then(|| first_value.to_owned())?, view)
    } else {
        return None;
    };
    let mut bytes = format!("str_as_bytes({view})");
    if cursor.eat("let ").is_some() {
        let name = cursor.name()?;
        cursor.eat(&format!(" = {bytes}; "))?;
        bytes = name.to_owned();
    }
    // Alone in the call, this text would be a template (`captured`).
    let literal = argument.starts_with('"')
        && end_of_literal(&argument) == Some(argument.len())
        && crate::parser::captured::is_template(&argument.replace("\\\"", "\""));
    if literal {
        return None;
    }
    let spelled = match (cursor.name()?, newline) {
        ("stdout_write" | "stdout_append", true) => "println",
        ("stderr_write" | "stderr_append", true) => "eprintln",
        ("stdout_write" | "stdout_append", false) => "print",
        ("stderr_write" | "stderr_append", false) => "eprint",
        _ => return None,
    };
    cursor.eat(&format!("({bytes}) }}"))?;
    Some((cursor.at, format!("{spelled}({argument})")))
}

/// `text` with `println` and `eprintln` where a block spells one, or `None`
/// where no block does. With `named`, `println(name)` stands for the line of
/// a copied name.
pub(super) fn spelled(text: &str, named: bool) -> Option<String> {
    const OPEN: &str = "{ let ";
    let mut output = String::with_capacity(text.len());
    let mut copied = 0;
    let mut from = 0;
    while let Some(found) = text[from..].find(OPEN) {
        let start = from + found;
        match call_at(text, start, named) {
            Some((end, call)) => {
                output.push_str(&text[copied..start]);
                output.push_str(&call);
                copied = end;
                from = end;
            }
            None => from = start + OPEN.len(),
        }
    }
    if copied == 0 {
        return None;
    }
    output.push_str(&text[copied..]);
    Some(output)
}
