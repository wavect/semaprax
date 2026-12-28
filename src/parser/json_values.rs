//! `v["user"][0].as_i64()`, `v["n"] = 3;`, `list.push(x);` and `{"a": [1, 2]}` on
//! a `Json` (`docs/JSON-VALUE-V1.md`), rewritten in the token stream as calls of
//! the provided functions (`text_spellings::json`).
//!
//! ```text
//! v["user"][0]              json_part(v.text, v.nodes, N)
//!                           N: json_item(…, json_field(…, 0, "user"), 0)
//! v["n"].as_i64()           json_as_i64(v.text, v.nodes, json_field(…, 0, "n"))
//! for x in v["list"] { … }  a loop over the nodes; `x` is a node of `v`
//! v["n"] = 3;               let json_1 = json_i64(3);
//!                           let json_2 = json_set_text(v.text, v.nodes, 0, "n", json_1.text);
//!                           v.nodes = json_set_nodes(v.nodes, v.text, 0, "n", json_1.nodes);
//!                           v.text = json_2;
//! let v: Json = {"a": [1]}; json_with(json_object(), "a", json_and(json_array(), json_i64(1)))
//! ```
//!
//! So a path of any length copies no part of the value, and a change is one of
//! two fields, which a loop admits where it admits no change of a whole record.
//!
//! What a name holds is read from its declaration (`names`). Two words are left
//! to the parser, which knows the types of values: `json_of(x)` is the `Json` of a
//! text, a number or a `bool`, and `json_at(…, i)` a member by a text and an
//! element by a number (`method_calls::free::json`). A file with a type `Json` of its own
//! keeps its tokens.

use std::collections::{BTreeMap, BTreeSet};

use super::assertions::{is, word};
use super::let_exit::{before, Layout};
use super::text_spellings::json;
use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::lexer::{self, Token, TokenKind};

mod names;
mod statements;

/// The words that make a file one with a `Json`.
const MAKERS: [&str; 10] = [
    "json_parse",
    "json_must",
    "json_object",
    "json_array",
    "json_null",
    "json_bool",
    "json_i64",
    "json_f64",
    "json_string",
    "json_value",
];
const PRINTS: [&str; 5] = ["println", "print", "eprintln", "eprint", "string_format"];
const READS: &str = "a `Json` has `v[key]`, `v[index]`, `v.get(key)`, `v.has(key)`, `v.len()`, \
                     `v.keys()`, `v.kind()`, `v.is_null()`, `v.as_i64()`, `v.as_f64()`, \
                     `v.as_string()`, `v.as_bool()`, `v.to_string()`, and with `let mut v` the \
                     statements `v[key] = x;` and `v.push(x);`";

/// What an expression is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Holds {
    Json,
    /// `Result<Json, string>`, with the `Json` under `Ok`.
    Result,
    /// `Option<Json>`.
    Option,
}

/// A name of a `Json` between two tokens.
struct Name<'a> {
    name: &'a str,
    from: usize,
    until: usize,
    /// The value and the name of its node, for the name of a loop.
    part: Option<(&'a str, String)>,
}

/// `v["a"][0]` from the name on.
struct Path {
    /// The name that owns the value.
    base: String,
    node: Vec<Token>,
    /// The token behind it.
    end: usize,
    /// The tokens in front of the last `[key]`, for a change, and that key.
    parent: Option<(Vec<Token>, (usize, usize))>,
    /// Whether it is a whole name and no part.
    whole: bool,
}

type Read<T> = Result<T, Diagnostic>;

struct Rewrite<'a> {
    tokens: &'a [Token],
    layout: Layout,
    path: &'a str,
    /// What each function of the file returns, if that is a `Json`.
    functions: BTreeMap<&'a str, Option<Holds>>,
    names: Vec<Name<'a>>,
    taken: BTreeSet<String>,
    changed: bool,
}

/// The tokens, and whether any of them changed.
pub(super) fn normalize(tokens: Vec<Token>, path: &str) -> Read<(Vec<Token>, bool)> {
    let candidate = (0..tokens.len()).any(|at| {
        word(&tokens, at).is_some_and(|word| word == json::NAME || MAKERS.contains(&word))
    });
    if !candidate || json::declared(&tokens) {
        return Ok((tokens, false));
    }
    let Some(layout) = Layout::new(&tokens) else {
        return Ok((tokens, false));
    };
    let mut rewrite = Rewrite {
        tokens: &tokens,
        layout,
        path,
        functions: BTreeMap::new(),
        names: Vec::new(),
        taken: (0..tokens.len())
            .filter_map(|at| word(&tokens, at).map(str::to_owned))
            .collect(),
        changed: false,
    };
    rewrite.signatures();
    rewrite.bindings();
    let output = rewrite.range(0, tokens.len())?;
    let changed = rewrite.changed;
    Ok(if changed {
        (output, true)
    } else {
        (tokens, false)
    })
}

/// The tokens of `template` at `anchor`, with `parts[n]` for the word `_n`. A name
/// of a provided function has the place of the token that asked for it, and every
/// other token none.
fn code(template: &str, parts: &[&[Token]], anchor: Span) -> Vec<Token> {
    let mut output = Vec::new();
    let mut tokens = lexer::lex(template, "").unwrap_or_default();
    tokens.pop();
    for token in tokens {
        let part = match &token.kind {
            TokenKind::Ident(word) => word
                .strip_prefix('_')
                .and_then(|number| number.parse::<usize>().ok())
                .and_then(|number| parts.get(number)),
            _ => None,
        };
        // Also the words that the parser turns into such a call: a function
        // that is brought in for a call has its place, and one without a width
        // means a token that no one wrote.
        let provided = matches!(&token.kind, TokenKind::Ident(word)
            if json::holds(word) || super::method_calls::free::JSON_WORDS.contains(&word.as_str()));
        match part {
            Some(part) => output.extend_from_slice(part),
            None if provided => output.push(Token {
                span: anchor,
                ..token
            }),
            None => output.push(Token {
                span: before(anchor),
                ..token
            }),
        }
    }
    output
}

impl<'a> Rewrite<'a> {
    fn is(&self, at: usize, kind: &TokenKind) -> bool {
        is(self.tokens, at, kind)
    }

    fn word(&self, at: usize) -> Option<&'a str> {
        word(self.tokens, at)
    }

    fn close(&self, at: usize) -> usize {
        self.layout.partner[at].unwrap_or(at)
    }

    /// The token behind `at`, past the whole group that `at` opens.
    fn next(&self, at: usize) -> usize {
        match self.tokens[at].kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => self.close(at) + 1,
            _ => at + 1,
        }
    }

    /// The first `kind` in `from..end` outside groups, or `end` where the group
    /// around `from` closes before one.
    fn find(&self, from: usize, end: usize, kind: &TokenKind) -> usize {
        let mut at = from;
        while at < end && !self.is(at, kind) {
            if matches!(
                self.tokens[at].kind,
                TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket
            ) {
                return end;
            }
            at = self.next(at);
        }
        at.min(end)
    }

    fn fresh(&mut self) -> String {
        let mut number = 1usize;
        loop {
            let name = format!("json_{number}");
            if self.taken.insert(name.clone()) {
                return name;
            }
            number += 1;
        }
    }

    fn refuse<T>(&self, at: usize, what: &str, help: &str) -> Read<T> {
        Err(
            Diagnostic::error("SPX-P106", what.to_owned(), self.tokens[at].span)
                .at_path(self.path)
                .with_help(help.to_owned()),
        )
    }

    /// Whether `at` is a member behind a `.`, not the end of a range `0..v.len()`.
    fn member(&self, at: usize) -> bool {
        at > 0 && self.is(at - 1, &TokenKind::Dot) && !(at > 1 && self.is(at - 2, &TokenKind::Dot))
    }

    /// The `Json` that the word at `at` names.
    fn named(&self, at: usize) -> Option<&Name<'a>> {
        let name = self.word(at)?;
        if self.member(at) || self.is(at + 1, &TokenKind::Colon) {
            return None;
        }
        self.names
            .iter()
            .rev()
            .find(|held| held.name == name && held.from <= at && at < held.until)
    }

    /// `path` as a call of `function`, whose first arguments are the two fields and
    /// the node. `rest` follows them.
    fn call(
        &self,
        function: &str,
        path: &Path,
        rest: &str,
        more: &[Token],
        at: usize,
    ) -> Vec<Token> {
        let base = &path.base;
        let template = format!("{function}(string_as_str({base}.text), {base}.nodes, _0{rest})");
        code(&template, &[&path.node, more], self.tokens[at].span)
    }

    /// The path that starts with the name at `at`, up to `end`.
    fn path(&mut self, at: usize, end: usize) -> Read<Option<Path>> {
        let Some(held) = self.named(at) else {
            return Ok(None);
        };
        let anchor = self.tokens[at].span;
        let (base, node, whole) = match &held.part {
            Some((base, node)) => ((*base).to_owned(), code(node, &[], anchor), false),
            None => (held.name.to_owned(), code("0", &[], anchor), true),
        };
        let mut path = Path {
            base,
            node,
            end: at + 1,
            parent: None,
            whole,
        };
        while path.end < end && self.is(path.end, &TokenKind::LBracket) {
            let open = path.end;
            let close = self.close(open);
            let key = self.range(open + 1, close)?;
            let node = self.call("json_at", &path, ", _1", &key, at);
            path.parent = Some((std::mem::replace(&mut path.node, node), (open + 1, close)));
            path.end = close + 1;
            path.whole = false;
        }
        Ok(Some(path))
    }

    /// The tokens of `from..end` with every form of a `Json` rewritten.
    fn range(&mut self, from: usize, end: usize) -> Read<Vec<Token>> {
        let mut output = Vec::with_capacity(end.saturating_sub(from));
        let mut at = from;
        while at < end {
            let form = match self.statement(at, end)? {
                Some(form) => Some(form),
                None => self.expression(at, end)?,
            };
            match form {
                Some((tokens, next)) => {
                    self.changed = true;
                    output.extend(tokens);
                    at = next;
                }
                None => {
                    output.push(self.tokens[at].clone());
                    at += 1;
                }
            }
        }
        Ok(output)
    }

    /// A value at `at` with the token behind it, or `None` for what stays.
    fn expression(&mut self, at: usize, end: usize) -> Read<Option<(Vec<Token>, usize)>> {
        if let Some(form) = self.constructor(at, end)? {
            return Ok(Some(form));
        }
        if let Some(form) = self.converted(at, end)? {
            return Ok(Some(form));
        }
        let Some(path) = self.path(at, end)? else {
            return Ok(None);
        };
        let whole = path.whole;
        if path.end < end && self.is(path.end, &TokenKind::Dot) {
            // `0..v` cannot be; `v.text` and `v.nodes` are what this writes.
            let method = self.word(path.end + 1).unwrap_or_default();
            if self.is(path.end + 2, &TokenKind::LParen) {
                return self.method(at, path, method).map(Some);
            }
            if whole && matches!(method, "text" | "nodes") {
                return Ok(None);
            }
        }
        if self.printed(at, path.end) {
            return Ok(Some((self.call("json_text", &path, "", &[], at), path.end)));
        }
        if whole {
            return Ok(None);
        }
        Ok(Some((self.call("json_part", &path, "", &[], at), path.end)))
    }

    /// Whether `at..end` is a whole argument of a call that prints it.
    fn printed(&self, at: usize, end: usize) -> bool {
        let Some(open) = self.layout.enclosing[at] else {
            return false;
        };
        self.is(open, &TokenKind::LParen)
            && open > 0
            && self
                .word(open - 1)
                .is_some_and(|name| PRINTS.contains(&name))
            && (open + 1 == at || self.is(at - 1, &TokenKind::Comma))
            && (self.close(open) == end || self.is(end, &TokenKind::Comma))
    }

    /// `v["n"].as_i64()` and its kin, with what is read behind the method.
    fn method(&mut self, at: usize, path: Path, method: &str) -> Read<(Vec<Token>, usize)> {
        let open = path.end + 2;
        let close = self.close(open);
        let args = close - open - 1;
        let end = close + 1;
        let anchor = self.tokens[at].span;
        let kind = |rewrite: &Self, kind: &str| {
            let kind_of = rewrite.call("json_kind", &path, "", &[], at);
            code(&format!("(_0 == \"{kind}\")"), &[&kind_of], anchor)
        };
        let tokens = match (method, args) {
            ("get", 1..) => {
                let key = self.range(open + 1, close)?;
                self.call("json_key_get", &path, ", _1", &key, at)
            }
            ("has" | "contains_key" | "contains", 1..) => {
                let key = self.range(open + 1, close)?;
                self.call("json_key_has", &path, ", _1", &key, at)
            }
            ("len", 0) => self.call("json_len", &path, "", &[], at),
            ("is_empty", 0) => {
                let length = self.call("json_len", &path, "", &[], at);
                code("(_0 == 0)", &[&length], anchor)
            }
            ("keys", 0) => self.call("json_keys", &path, "", &[], at),
            ("kind" | "type_name", 0) => self.call("json_kind", &path, "", &[], at),
            ("is_null", 0) => kind(self, "null"),
            ("is_array", 0) => kind(self, "array"),
            ("is_object", 0) => kind(self, "object"),
            ("is_string", 0) => kind(self, "string"),
            ("is_number", 0) => kind(self, "number"),
            ("is_bool" | "is_boolean", 0) => kind(self, "bool"),
            ("clone", 0) => self.call("json_part", &path, "", &[], at),
            ("to_string", 0) => self.call("json_text", &path, "", &[], at),
            ("as_i64" | "as_int", 0) => return self.scalar(at, &path, "i64", end),
            ("as_f64" | "as_float" | "as_number", 0) => return self.scalar(at, &path, "f64", end),
            ("as_bool", 0) => return self.scalar(at, &path, "bool", end),
            ("as_string" | "as_str", 0) => return self.scalar(at, &path, "string", end),
            ("push" | "set" | "insert", _) => {
                let form = if method == "push" {
                    "push(x);"
                } else {
                    "set(key, x);"
                };
                return self.refuse(
                    at,
                    &format!("`{method}` of a `Json` is no value and no statement here"),
                    &format!("write the statement `v.{form}` on a `let mut v`"),
                );
            }
            _ => {
                return self.refuse(
                    path.end + 1,
                    &format!("a `Json` has no method `{method}` with these arguments"),
                    READS,
                );
            }
        };
        Ok((tokens, end))
    }

    /// The scalar at `path` as an `Option`, or as the value that a method behind
    /// it takes out.
    fn scalar(
        &mut self,
        at: usize,
        path: &Path,
        ty: &str,
        end: usize,
    ) -> Read<(Vec<Token>, usize)> {
        let anchor = self.tokens[at].span;
        let value = self.call(&format!("json_as_{ty}"), path, "", &[], at);
        if !self.is(end, &TokenKind::Dot) || !self.is(end + 2, &TokenKind::LParen) {
            return Ok((value, end));
        }
        let open = end + 2;
        let close = self.close(open);
        match self.word(end + 1) {
            Some("unwrap" | "expect") => Ok((
                self.call(&format!("json_{ty}_at"), path, "", &[], at),
                close + 1,
            )),
            // The other scalars have an `unwrap_or` of their own.
            Some("unwrap_or") if ty == "string" && close > open + 1 => {
                let other = self.range(open + 1, close)?;
                let name = self.fresh();
                let template = format!("match _0 {{ Some({name}) => {name}, None => _1, }}");
                Ok((code(&template, &[&value, &other], anchor), close + 1))
            }
            _ => Ok((value, end)),
        }
    }

    /// `i64(v["n"])`, `f64(v["x"])` and `str(v)`.
    fn converted(&mut self, at: usize, end: usize) -> Read<Option<(Vec<Token>, usize)>> {
        let function = match self.word(at) {
            Some("i64" | "int") => "json_i64_at",
            Some("f64" | "float") => "json_f64_at",
            Some("str") => "json_text",
            _ => return Ok(None),
        };
        if !self.is(at + 1, &TokenKind::LParen)
            || self.member(at)
            || self
                .functions
                .contains_key(self.word(at).unwrap_or_default())
        {
            return Ok(None);
        }
        let close = self.close(at + 1);
        if close >= end || self.named(at + 2).is_none() {
            return Ok(None);
        }
        Ok(self
            .path(at + 2, close)?
            .filter(|path| path.end == close)
            .map(|path| (self.call(function, &path, "", &[], at), close + 1)))
    }

    /// `Json::parse(x)`, `json_parse(x).unwrap()` and `json!({ … })`.
    fn constructor(&mut self, at: usize, end: usize) -> Read<Option<(Vec<Token>, usize)>> {
        let anchor = self.tokens[at].span;
        let (function, open) = match self.word(at) {
            _ if self.member(at) => return Ok(None),
            Some("Json" | "JSON") if self.is(at + 1, &TokenKind::ColonColon) => {
                let function = match self.word(at + 2) {
                    Some("parse" | "from_str" | "decode") => "json_parse",
                    Some("object" | "new_object") => "json_object",
                    Some("array" | "new_array") => "json_array",
                    Some("null") => "json_null",
                    Some("from") => "json_of",
                    _ => return Ok(None),
                };
                (function, at + 3)
            }
            Some("json") if self.is(at + 1, &TokenKind::Bang) => ("json_of", at + 2),
            Some("json_parse") if !self.functions.contains_key("json_parse") => {
                ("json_parse", at + 1)
            }
            Some("json_value") if !self.functions.contains_key("json_value") => ("json_of", at + 1),
            _ => return Ok(None),
        };
        if open >= end || !self.is(open, &TokenKind::LParen) {
            return Ok(None);
        }
        let close = self.close(open);
        if function == "json_parse" && close == open + 1 {
            return Ok(None);
        }
        if function == "json_of" && close > open + 1 {
            return Ok(Some((self.value(open + 1, close)?, close + 1)));
        }
        let args = self.range(open + 1, close)?;
        // Another text than a name or a literal gets a name, as only that is lent.
        let named = close == open + 2;
        let taken = self.is(close + 1, &TokenKind::Dot)
            && matches!(self.word(close + 2), Some("unwrap" | "expect"))
            && self.is(close + 3, &TokenKind::LParen);
        if function == "json_parse" && taken {
            let function = if named { "json_must" } else { "json_must_of" };
            let tokens = code(&format!("{function}(_0)"), &[&args], anchor);
            return Ok(Some((tokens, self.close(close + 3) + 1)));
        }
        let function = if function == "json_parse" && !named {
            "json_parse_of"
        } else {
            function
        };
        if self.word(at) == Some(function) {
            return Ok(None);
        }
        Ok(Some((
            code(&format!("{function}(_0)"), &[&args], anchor),
            close + 1,
        )))
    }

    /// The value `from..end` as a `Json`.
    fn value(&mut self, from: usize, end: usize) -> Read<Vec<Token>> {
        let tokens = self.tokens;
        let anchor = tokens[from].span;
        match &tokens[from].kind {
            TokenKind::LBrace if self.close(from) + 1 == end && self.is_object(from) => {
                let mut value = code("json_object()", &[], anchor);
                let mut at = from + 1;
                while at + 1 < end {
                    let next = self.find(at, end - 1, &TokenKind::Comma);
                    if !self.is(at + 1, &TokenKind::Colon) || at + 2 >= next {
                        return self.refuse(
                            at,
                            "a member of an object is `\"key\": value`",
                            "write the key as a text; for a key that a name holds write \
                             `v[name] = value;` behind the `let mut v: Json = {};`",
                        );
                    }
                    let part = self.value(at + 2, next)?;
                    let place = tokens[at].span;
                    let key = &tokens[at..=at];
                    value = code("json_with(_0, _1, _2)", &[&value, key, &part], place);
                    at = next + 1;
                }
                Ok(value)
            }
            TokenKind::LBracket if self.close(from) + 1 == end => {
                let mut value = code("json_array()", &[], anchor);
                let mut at = from + 1;
                while at + 1 < end {
                    let next = self.find(at, end - 1, &TokenKind::Comma);
                    let part = self.value(at, next)?;
                    let place = tokens[at].span;
                    value = code("json_and(_0, _1)", &[&value, &part], place);
                    at = next + 1;
                }
                Ok(value)
            }
            TokenKind::Ident(word) if word == "null" && from + 1 == end => {
                Ok(code("json_null()", &[], anchor))
            }
            _ => {
                let value = self.range(from, end)?;
                if self.holds(from, end) == Some(Holds::Json) {
                    return Ok(value);
                }
                Ok(code("json_of(_0)", &[&value], anchor))
            }
        }
    }

    /// Whether the `{` at `open` starts an object and no block.
    fn is_object(&self, open: usize) -> bool {
        self.close(open) == open + 1
            || matches!(self.tokens[open + 1].kind, TokenKind::String(_))
                && self.is(open + 2, &TokenKind::Colon)
    }
}
