//! `string_split(text, separator)` and `string_lines(text)`, also written
//! `text.split(separator)` and `text.lines()`: functions the compiler provides
//! as source (`docs/TEXT-TOOLKIT-V1.md`, split and lines).
//!
//! A file that calls one and does not declare it is read as if the function
//! stood at its end. The functions are ordinary source over `string_find`,
//! `string_slice` and `Vec<string>`, so every engine runs them as it runs the
//! file's own functions, with the limits and failure statuses of those
//! operations. `fmt` keeps the call and leaves the function out (`left_out`).
//!
//! The function spelling brings its function in from the tokens. The method
//! spelling does so only where `method_calls` reads the receiver as text,
//! which the parse decides: such a file is parsed again with the function,
//! and once more for each function that a typed result then brings in. Every token of a provided function has the span of the call that
//! brought it in, so a failure inside it points at that call.

use std::sync::{Arc, Mutex};

use crate::ast::Span;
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

fn opens_call(tokens: &[Token], index: usize) -> bool {
    matches!(
        tokens.get(index + 1).map(|token| &token.kind),
        Some(TokenKind::LParen)
    )
}

/// Whether the file declares a function `name` or names it otherwise, as an
/// import does. Such a file keeps its own meaning of the name.
fn declares(tokens: &[Token], name: &str) -> bool {
    (0..tokens.len()).any(|index| {
        word(tokens, index) == Some(name)
            && (!opens_call(tokens, index)
                || index.checked_sub(1).and_then(|before| word(tokens, before)) == Some("fn"))
    })
}

/// The first call of the function `name`.
fn function_call(tokens: &[Token], name: &str) -> Option<Span> {
    (0..tokens.len())
        .find(|index| word(tokens, *index) == Some(name) && opens_call(tokens, *index))
        .map(|index| tokens[index].span)
}

/// Whether some value is asked for the method `name`.
fn method_call(tokens: &[Token], name: &str) -> bool {
    (1..tokens.len()).any(|index| {
        word(tokens, index) == Some(name)
            && opens_call(tokens, index)
            && matches!(tokens[index - 1].kind, TokenKind::Dot)
    })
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

/// Put the function `source` before the end of `tokens`, every token of it at
/// `call`. The identity of the function is the module's name and its own.
fn append(tokens: &mut Vec<Token>, source: &str, path: &str, call: Span) -> bool {
    let source = source.replace("MODULE", &module(tokens, path));
    let Ok(mut provided) = lexer::lex(&source, path) else {
        return false;
    };
    let Some(end) = tokens.pop() else {
        return false;
    };
    provided.pop();
    for token in &mut provided {
        token.span = call;
    }
    tokens.append(&mut provided);
    tokens.push(end);
    true
}

/// Name, the method that `method_calls` reads for it or `""`, and source.
pub(super) type Function = (&'static str, &'static str, &'static str);

const OWN: [Function; 2] = [
    (SPLIT, "split", SPLIT_SOURCE),
    (LINES, "lines", LINES_SOURCE),
];

/// Every provided function, in the order a file gets them.
fn functions() -> impl Iterator<Item = Function> {
    OWN.into_iter()
        .chain(super::joined::FUNCTIONS)
        .chain(super::replace::FUNCTIONS)
        .chain(super::char_classes::FUNCTIONS)
        .chain(super::number::FUNCTIONS)
}

/// Whether the compiler provides a function `name`.
pub(in crate::parser) fn provides(name: &str) -> bool {
    functions().any(|(provided, _, _)| provided == name)
}

/// The method calls that one parse read where the method means a provided
/// function: its name and the span of the first such call.
#[derive(Clone, Default)]
pub(in crate::parser) struct Methods(Arc<Mutex<Vec<(&'static str, Span)>>>);

impl Methods {
    /// `method_calls` read a method as the provided function `name`.
    pub(in crate::parser) fn read(&self, name: &'static str, call: Span) {
        if let Ok(mut calls) = self.0.lock() {
            if calls.iter().all(|(known, _)| *known != name) {
                calls.push((name, call));
            }
        }
    }
}

/// What one parse was given beyond the file.
#[derive(Default)]
pub(in crate::parser) struct Provided {
    /// The tokens of the file, kept while a method call may still bring a
    /// function in.
    pending: Option<Vec<Token>>,
    /// The call of each provided function, and whether a token of the file
    /// has that very span: the name of a function call has, a method call
    /// spans several tokens.
    calls: Vec<(Span, bool)>,
}

/// The tokens of the file followed by the functions that it calls by name and
/// leaves out.
pub(in crate::parser) fn provide(mut tokens: Vec<Token>, path: &str) -> (Vec<Token>, Provided) {
    let mut provided = Provided::default();
    let mut open = false;
    for (name, method, source) in functions() {
        if declares(&tokens, name) {
            continue;
        }
        match function_call(&tokens, name) {
            Some(call) => {
                if append(&mut tokens, source, path, call) {
                    provided.calls.push((call, true));
                }
            }
            None => open |= !method.is_empty() && method_call(&tokens, method),
        }
    }
    if open {
        provided.pending = Some(tokens.clone());
    }
    (tokens, provided)
}

impl Provided {
    /// The tokens to parse again, when the parse read a method call whose
    /// function the file does not hold yet. `None` ends the rounds.
    pub(in crate::parser) fn again(&mut self, methods: &Methods, path: &str) -> Option<Vec<Token>> {
        let mut tokens = self.pending.take()?;
        let calls = methods.0.lock().ok()?.clone();
        let mut added = false;
        for (name, _, source) in functions() {
            let Some((_, call)) = calls.iter().find(|(read, _)| *read == name) else {
                continue;
            };
            let call = *call;
            if declares(&tokens, name) || function_call(&tokens, name).is_some() {
                continue;
            }
            if append(&mut tokens, source, path, call) {
                self.calls.push((call, false));
                added = true;
            }
        }
        if !added {
            return None;
        }
        // A later parse may read a method that this one could not type.
        self.pending = Some(tokens.clone());
        Some(tokens)
    }

    /// Leave the file's own tokens: editor tools search them by source offset.
    pub(in crate::parser) fn strip(&self, tokens: &mut Vec<Token>) {
        for (call, in_file) in &self.calls {
            let mut own = *in_file;
            tokens.retain(|token| token.span != *call || std::mem::take(&mut own));
        }
    }
}
