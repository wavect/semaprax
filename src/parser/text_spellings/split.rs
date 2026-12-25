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
//! spelling does so only where `method_calls` knows the type of the receiver,
//! which the parse decides, and so does the text of an `f64` (`decimals`): such
//! a file is parsed again with the function, and once more for each function that a typed result then brings in. Every token
//! of a provided function has the span of the call that brought it in, so a
//! failure inside it points at that call.
//!
//! A file that declares one of them itself keeps its own for its own calls. A
//! provided function never calls that one: `clash` refuses the file instead.
//!
//! The functions stand in the order of [`functions`], whichever parse brought
//! them in. The text that `fmt` prints calls each by its name, so parsing it
//! gives the same order and `left_out` can leave every one of them out.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::ast::{Program, Span};
use crate::diagnostic::Diagnostic;
use crate::lexer::{self, Token, TokenKind};

use super::clash::{Callers, Clash};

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
/// The `\r` is read as a byte: a slice of one byte would split `é` at the end
/// of a line. The room doubles, so one pass is enough.
const LINES_SOURCE: &str = r#"
@id("MODULE.string_lines")
fn string_lines(text: borrow str) -> Vec<string>
{
    let whole = string_from_str(text);
    let length = string_len(whole);
    let mut lines = vec_with_capacity<string>(8usize);
    let mut room = 8;
    let mut made = 0;
    let mut start = 0;
    while start < length {
        let found = string_find(whole, "\n", start);
        let end = if found < 0 { length } else { found };
        let stop = if end > start && string_byte_at(whole, end - 1) == 13 { end - 1 } else { end };
        if made == room {
            lines = vec_reserve_owned<string>(lines, usize_from_i64(room));
            room = room + room;
        }
        lines = vec_push<string>(lines, string_slice(whole, start, stop));
        made = made + 1;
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
    ) || (word(tokens, index) == Some(super::lists::REVERSE)
        // The canonical form of values.reverse() spells its scalar type.
        && matches!(tokens.get(index + 1..index + 5), Some([
            Token { kind: TokenKind::Lt, .. },
            Token { kind: TokenKind::Ident(_), .. },
            Token { kind: TokenKind::Gt, .. },
            Token { kind: TokenKind::LParen, .. },
        ])))
}

/// The name in the declaration or the import of a function `name`.
fn definition(tokens: &[Token], name: &str) -> Option<Span> {
    (1..tokens.len())
        .find(|index| {
            word(tokens, *index) == Some(name)
                && matches!(word(tokens, index - 1), Some("fn" | "as"))
        })
        .map(|index| tokens[index].span)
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

/// Whether some value is asked for one of the `methods`.
fn method_call(tokens: &[Token], methods: &str) -> bool {
    (1..tokens.len()).any(|index| {
        word(tokens, index).is_some_and(|name| methods.split('|').any(|one| one == name))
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

/// Name, the methods that `method_calls` reads for it with `|` between them or
/// `""`, and source.
pub(super) type Function = (&'static str, &'static str, &'static str);

const OWN: [Function; 2] = [
    (SPLIT, "split", SPLIT_SOURCE),
    (LINES, "lines", LINES_SOURCE),
];

/// Every provided function, in the order a file gets them.
pub(super) fn functions() -> impl Iterator<Item = Function> {
    OWN.into_iter()
        .chain(super::joined::FUNCTIONS)
        .chain(super::replace::FUNCTIONS)
        .chain(super::char_classes::FUNCTIONS)
        .chain(super::read_numbers::FUNCTIONS)
        .chain(super::number::FUNCTIONS)
        .chain(super::characters::FUNCTIONS)
        .chain(super::lists::FUNCTIONS)
        .chain(super::filled::FUNCTIONS)
        .chain(super::arithmetic::FUNCTIONS)
        .chain(super::statistics::FUNCTIONS)
        .chain(super::shortest::FUNCTIONS)
        .chain(super::decimals::FUNCTIONS)
        .chain(super::roots::FUNCTIONS)
        .chain(super::trigonometric::FUNCTIONS)
        .chain(super::transcendental::FUNCTIONS)
        .chain(super::command_line::FUNCTIONS)
        .chain(super::words::FUNCTIONS)
}

/// Whether the compiler provides a function `name`.
pub(in crate::parser) fn provides(name: &str) -> bool {
    rank(name).is_some()
}

/// The place of the provided function `name` among those that a file gets.
pub(in crate::parser) fn rank(name: &str) -> Option<usize> {
    functions().position(|(provided, _, _)| provided == name)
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

    /// The call at `call` is gone: what stood there became part of another
    /// call, as the list of `[[0; w]; h]` became the rows. A function that
    /// only this call asked for is not brought in.
    pub(in crate::parser) fn unread(&self, name: &str, call: Span) {
        if let Ok(mut calls) = self.0.lock() {
            calls.retain(|(known, at)| *known != name || *at != call);
        }
    }
}

/// Which provided names and methods the tokens hold as words, from one walk.
/// A function whose name and methods are no words of the file, and that no
/// method asked for, is neither called nor declared there: `fill` passes it by
/// without reading the tokens again. There are far more provided functions than
/// a file uses, so without this every parse walks its file once per function.
struct Words(HashMap<&'static str, bool>);

impl Words {
    fn of(tokens: &[Token]) -> Self {
        let mut words = Self(
            functions()
                .flat_map(|(name, methods, _)| std::iter::once(name).chain(methods.split('|')))
                .map(|word| (word, false))
                .collect(),
        );
        words.read(tokens);
        words
    }

    /// Note the words of `tokens`, also those of a function put in later: a
    /// provided function may call another one.
    fn read(&mut self, tokens: &[Token]) {
        for token in tokens {
            if let TokenKind::Ident(word) = &token.kind {
                if let Some(held) = self.0.get_mut(word.as_str()) {
                    *held = true;
                }
            }
        }
    }

    fn hold(&self, name: &str, methods: &str) -> bool {
        std::iter::once(name)
            .chain(methods.split('|'))
            .any(|word| self.0.get(word) == Some(&true))
    }
}

/// What one parse was given beyond the file.
#[derive(Default)]
pub(in crate::parser) struct Provided {
    /// The tokens of the file alone, kept while a method call may still bring
    /// a function in.
    file: Option<Vec<Token>>,
    /// The provided functions that methods asked for, with the first call.
    read: Vec<(&'static str, Span)>,
    /// The call of each provided function, and whether a token of the file
    /// has that very span: the name of a function call has, and so may an
    /// `f64` value of `string_format`; a method call spans several tokens.
    calls: Vec<(Span, bool)>,
    /// The functions of the file that a provided one would call.
    clashes: Vec<Clash>,
}

/// The tokens of the file followed by the functions that it calls by name and
/// leaves out.
pub(in crate::parser) fn provide(tokens: Vec<Token>, path: &str) -> (Vec<Token>, Provided) {
    let mut provided = Provided::default();
    let tokens = provided.fill(tokens, path);
    (tokens, provided)
}

impl Provided {
    /// The tokens of the file followed by every function that it calls by name
    /// or that a method in `read` means, in the order of [`functions`].
    fn fill(&mut self, mut tokens: Vec<Token>, path: &str) -> Vec<Token> {
        let own = tokens.len();
        // An `f64` in one of these calls means a provided function too, also
        // where the call is a line with a template.
        let calls = |names: &[&str]| {
            (0..own).any(|index| word(&tokens, index).is_some_and(|name| names.contains(&name)))
        };
        let mut open = calls(&super::decimals::WRITTEN)
            || tokens[..own]
                .iter()
                .any(|token| matches!(&token.kind, TokenKind::String(text) if text.contains('{')))
                && calls(&super::decimals::PRINTED);
        // `day.names[i]` means one where the field is a `Vec<string>`.
        open |= (2..own).any(|index| {
            tokens[index].kind == TokenKind::LBracket
                && word(&tokens, index - 1).is_some()
                && tokens[index - 2].kind == TokenKind::Dot
        });
        // `i64(text)` and `sum(v)` mean one, and `i64(number)` does not.
        open |= (0..own).any(|index| {
            word(&tokens, index).is_some_and(|name| {
                super::read_numbers::WORDS.contains(&name)
                    || super::super::method_calls::free::WORDS.contains(&name)
            }) && opens_call(&tokens, index)
        });
        // `x.to_string()` means one where `x` is an `f64`.
        open |= calls(&["to_string"]);
        // `[0; n]` and `let (a, b) = parts;` mean one where the value is a list.
        open |= super::super::repeated_lists::stands_in(&tokens[..own])
            || (1..own).any(|index| {
                word(&tokens, index - 1) == Some("let")
                    && matches!(tokens[index].kind, TokenKind::LParen | TokenKind::LBracket)
            });
        self.calls.clear();
        self.clashes.clear();
        let mut callers = Callers::default();
        let mut words = Words::of(&tokens);
        for (name, methods, source) in functions() {
            if !words.hold(name, methods) && self.read.iter().all(|(read, _)| *read != name) {
                continue;
            }
            // The rows of one function with several methods bring it in once.
            if declares(&tokens[own.saturating_sub(1)..], name) {
                continue;
            }
            let file = &tokens[..own.saturating_sub(1)];
            let inner = callers.of(name);
            if declares(file, name) {
                // A name that no function has, such as a local one, leaves the
                // provided caller its function.
                let Some((root, call)) = inner else {
                    continue;
                };
                if let Some(declared) = definition(file, name) {
                    callers.add(source, root, call);
                    self.clashes.push(Clash {
                        name,
                        root,
                        source,
                        declared,
                    });
                    continue;
                }
            }
            let by_name = function_call(&tokens, name);
            let read = self.read.iter().find(|(read, _)| *read == name);
            match by_name.or(read.map(|(_, call)| *call)) {
                Some(call) => {
                    let in_file = tokens[..own].iter().any(|token| token.span == call);
                    let root = inner.map_or(name, |(root, _)| root);
                    callers.add(source, root, call);
                    let end = tokens.len().saturating_sub(1);
                    if append(&mut tokens, source, path, call) {
                        words.read(&tokens[end..]);
                        self.calls.push((call, in_file));
                    }
                }
                None => open |= !methods.is_empty() && method_call(&tokens, methods),
            }
        }
        self.file = open.then(|| {
            let end = tokens.len().saturating_sub(1);
            let body = own.saturating_sub(1);
            tokens[..body]
                .iter()
                .chain(&tokens[end..])
                .cloned()
                .collect()
        });
        tokens
    }

    /// The tokens to parse again, when the parse read a method call whose
    /// function the file does not hold yet. `None` ends the rounds: every other
    /// answer makes `read` longer, by names of [`functions`] only.
    pub(in crate::parser) fn again(&mut self, methods: &Methods, path: &str) -> Option<Vec<Token>> {
        let file = self.file.take()?;
        let known = self.read.len();
        for (name, call) in methods.0.lock().ok()?.iter() {
            let held = self.read.iter().any(|(read, _)| read == name);
            if provides(name)
                && !held
                && !declares(&file, name)
                && function_call(&file, name).is_none()
            {
                self.read.push((*name, *call));
            }
        }
        (self.read.len() > known).then(|| self.fill(file, path))
    }

    /// Refuse a file whose own function a provided one would call.
    pub(in crate::parser) fn check(&self, program: &Program, path: &str) -> Result<(), Diagnostic> {
        self.clashes
            .iter()
            .try_for_each(|clash| clash.check(program, path))
    }

    /// Leave the file's own tokens: editor tools search them by source offset.
    pub(in crate::parser) fn strip(&self, tokens: &mut Vec<Token>) {
        for (call, in_file) in &self.calls {
            let mut own = *in_file;
            tokens.retain(|token| token.span != *call || std::mem::take(&mut own));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provided(source: &str) -> Vec<Token> {
        provide(lexer::lex(source, "words.spx").unwrap(), "words.spx").0
    }

    #[test]
    fn every_called_function_comes_with_the_ones_that_it_calls() {
        for (called, _, _) in functions() {
            let tokens = provided(&format!("module words;\nfn f() -> i64 {{ {called}(1) }}\n"));
            for (name, _, _) in functions() {
                assert_eq!(
                    function_call(&tokens, name).is_some(),
                    definition(&tokens, name).is_some(),
                    "{called} and {name}"
                );
            }
        }
    }

    #[test]
    fn a_file_without_the_words_keeps_its_tokens() {
        let source = "module words;\nfn f(x: i64) -> i64 { g(x) }\n";
        let own = lexer::lex(source, "words.spx").unwrap();
        assert_eq!(provided(source).len(), own.len());
    }
}
