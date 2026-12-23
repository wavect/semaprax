//! `string_split(text, separator)` and `string_lines(text)`, also written
//! `text.split(separator)` and `text.lines()`: functions the compiler provides
//! as source (`docs/TEXT-TOOLKIT-V1.md`, split and lines).
//!
//! A file that calls one and does not declare it is read as if the function
//! stood at its end. The functions are ordinary source over `string_find`,
//! `string_slice` and `Vec<string>`, so every engine runs them as it runs the
//! file's own functions, with the limits and failure statuses of those
//! operations, and `fmt` prints them like any other parse-level spelling.

use crate::lexer::{self, Token, TokenKind};

pub(in crate::parser) const SPLIT: &str = "string_split";
pub(in crate::parser) const LINES: &str = "string_lines";

/// Every field in order. Two neighbouring separators hold an empty field
/// between them, and so do the ends: `",x,"` has three fields.
const SPLIT_SOURCE: &str = r#"
@id("MODULE.string_split")
fn string_split(text: borrow str, separator: borrow str) -> Vec<string>
    requires string_len(separator) > 0
{
    let whole = string_from_str(text);
    let mark = string_from_str(separator);
    let step = string_len(mark);
    let mut total = 1;
    let mut at = string_find(whole, mark, 0);
    while at >= 0 {
        total = total + 1;
        at = string_find(whole, mark, at + step);
    }
    let mut fields = vec_with_capacity<string>(usize_from_i64(total));
    let mut start = 0;
    let mut made = 0;
    while made < total {
        let found = string_find(whole, mark, start);
        let end = if found < 0 { string_len(whole) } else { found };
        fields = vec_push<string>(fields, string_slice(whole, start, end));
        start = end + step;
        made = made + 1;
    }
    fields
}
"#;

/// Every line without its `\n` or `\r\n`. A final line needs no terminator,
/// and a terminator at the end opens no further line: `"a\nb\n"` has two.
const LINES_SOURCE: &str = r#"
@id("MODULE.string_lines")
fn string_lines(text: borrow str) -> Vec<string>
{
    let whole = string_from_str(text);
    let length = string_len(whole);
    let mut total = 0;
    let mut at = 0;
    while at < length {
        let found = string_find(whole, "\n", at);
        total = total + 1;
        at = if found < 0 { length } else { found + 1 };
    }
    let mut lines = vec_with_capacity<string>(usize_from_i64(total));
    let mut start = 0;
    while start < length {
        let found = string_find(whole, "\n", start);
        let end = if found < 0 { length } else { found };
        let stop = if end > start && string_slice(whole, end - 1, end) == "\r" { end - 1 } else { end };
        lines = vec_push<string>(lines, string_slice(whole, start, stop));
        start = end + 1;
    }
    lines
}
"#;

fn word(tokens: &[Token], index: usize) -> Option<&str> {
    match tokens.get(index).map(|token| &token.kind) {
        Some(TokenKind::Ident(word)) => Some(word),
        _ => None,
    }
}

/// Whether the file calls `name` or the method `method` and neither declares
/// a function `name` nor names it otherwise, as an import does.
fn wanted(tokens: &[Token], name: &str, method: &str) -> bool {
    let mut called = false;
    for index in 0..tokens.len() {
        let Some(found) = word(tokens, index) else {
            continue;
        };
        let before = index.checked_sub(1).map(|before| &tokens[before].kind);
        if found == name && matches!(before, Some(TokenKind::Ident(word)) if word == "fn") {
            return false;
        }
        let call = matches!(
            tokens.get(index + 1).map(|token| &token.kind),
            Some(TokenKind::LParen)
        );
        if found == name && !call {
            return false;
        }
        called |=
            call && (found == name || (found == method && matches!(before, Some(TokenKind::Dot))));
    }
    called
}

/// The module the file declares, or the one its name gives it.
fn module(tokens: &[Token], path: &str) -> String {
    let mut name = String::new();
    if word(tokens, 0) == Some("module") {
        for token in &tokens[1..] {
            match &token.kind {
                TokenKind::Ident(part) => name.push_str(part),
                TokenKind::Dot => name.push('.'),
                _ => break,
            }
        }
    }
    if name.is_empty() {
        name = super::super::file_defaults::module_of(path).unwrap_or_else(|| "app".to_owned());
    }
    name
}

/// The tokens of the file followed by the functions it calls and leaves out.
/// Their tokens all stand at the end of the file, where a diagnostic or a
/// failure inside one of them is reported. The identity of each is the
/// module's name and the function's.
pub(in crate::parser) fn provide(mut tokens: Vec<Token>, path: &str) -> Vec<Token> {
    for (name, method, source) in [
        (SPLIT, "split", SPLIT_SOURCE),
        (LINES, "lines", LINES_SOURCE),
    ] {
        if !wanted(&tokens, name, method) {
            continue;
        }
        let source = source.replace("MODULE", &module(&tokens, path));
        let Ok(mut provided) = lexer::lex(&source, path) else {
            continue;
        };
        let Some(end) = tokens.pop() else {
            continue;
        };
        provided.pop();
        for token in &mut provided {
            token.span = end.span;
        }
        tokens.append(&mut provided);
        tokens.push(end);
    }
    tokens
}
