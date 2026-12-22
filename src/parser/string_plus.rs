//! `a + b` over strings: parse-level spelling of `string_concat(a, b)`.
//!
//! `+` never had a string meaning, so the rewrite applies only where an operand
//! is certainly a `string` from what the source spells: a literal, a call whose
//! declared result is `string`, or a name declared as one. No accepted program
//! changes meaning. Contracts keep the operator refusal, because concatenation
//! allocates and consumes.

use std::collections::{btree_map::Entry, BTreeMap};

use crate::ast::{BinaryOp, Expr, ExprKind, Type};
use crate::lexer::{Token, TokenKind};

use super::{lazy_run, Parser};

const CONCAT: &str = "string_concat";
const STRING_CALLS: [&str; 8] = [
    CONCAT,
    "string_from_char",
    "string_from_i64",
    "string_from_str",
    "string_from_usize",
    "string_slice",
    "string_take",
    "string_trim",
];

/// The token range in which a declared name has a type the source shows.
struct Scope {
    from: usize,
    until: usize,
    /// The type as one word, or `None` when it is not one.
    ty: Option<String>,
}

/// What a file declares about types, keyed by token positions so a parse that
/// rewinds the cursor sees the same facts.
#[derive(Default)]
pub(super) struct Strings {
    /// The one-word result types of this file's functions. A name declared
    /// twice, or also as something else, has none.
    functions: BTreeMap<String, Option<String>>,
    /// The token closing the innermost block around each token.
    closes: Vec<usize>,
    names: BTreeMap<String, Vec<Scope>>,
}

impl Strings {
    pub(super) fn inventory(tokens: &[Token]) -> Self {
        let word = |index: usize| match tokens.get(index).map(|token| &token.kind) {
            Some(TokenKind::Ident(word)) => Some(word.as_str()),
            _ => None,
        };
        let mut functions = BTreeMap::new();
        for index in 0..tokens.len() {
            let Some(name) = word(index) else { continue };
            let before = index.checked_sub(1).and_then(word);
            if before == Some("fn") {
                let result = result_word(tokens, index + 1);
                match functions.entry(name.to_owned()) {
                    Entry::Vacant(entry) => {
                        entry.insert(result);
                    }
                    Entry::Occupied(mut entry) if *entry.get() != result => {
                        entry.insert(None);
                    }
                    Entry::Occupied(_) => {}
                }
            } else if matches!(before, Some("let" | "mut" | "as"))
                || tokens
                    .get(index + 1)
                    .is_some_and(|token| token.kind == TokenKind::Colon)
            {
                functions.insert(name.to_owned(), None);
            }
        }
        let mut closes = vec![tokens.len(); tokens.len()];
        let mut open = vec![tokens.len()];
        for (index, token) in tokens.iter().enumerate().rev() {
            if token.kind == TokenKind::RBrace {
                open.push(index);
            }
            closes[index] = *open.last().expect("the file scope stays open");
            if token.kind == TokenKind::LBrace && open.len() > 1 {
                open.pop();
            }
        }
        Self {
            functions,
            closes,
            names: BTreeMap::new(),
        }
    }

    fn declare(&mut self, name: &str, from: usize, until: usize, ty: Option<String>) {
        self.names
            .entry(name.to_owned())
            .or_default()
            .push(Scope { from, until, ty });
    }

    fn known(&self, name: &str, cursor: usize) -> Option<&str> {
        self.names
            .get(name)?
            .iter()
            .filter(|scope| scope.from <= cursor && cursor <= scope.until)
            .max_by_key(|scope| scope.from)?
            .ty
            .as_deref()
    }
}

/// The one-word result type of the signature after a function name.
fn result_word(tokens: &[Token], open: usize) -> Option<String> {
    if tokens.get(open).map(|token| &token.kind) != Some(&TokenKind::LParen) {
        return None;
    }
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => {
                depth -= 1;
                if depth == 0 {
                    let kind = |offset: usize| tokens.get(index + offset).map(|token| &token.kind);
                    return match (kind(1), kind(2), kind(3)) {
                        (_, _, Some(TokenKind::Lt | TokenKind::Dot | TokenKind::LParen)) => None,
                        (Some(TokenKind::Arrow), Some(TokenKind::Ident(word)), _) => {
                            Some(word.clone())
                        }
                        _ => None,
                    };
                }
            }
            TokenKind::LBrace | TokenKind::RBrace | TokenKind::Eof => return None,
            _ => {}
        }
    }
    None
}

/// A type without arguments, as the one word that names it.
fn type_word(ty: &Type) -> Option<String> {
    let word = ty.to_string();
    (!word.contains(['<', '(', '['])).then_some(word)
}

impl Parser {
    /// Record the parameters of the body whose `{` the cursor is on. A closure
    /// parameter may reuse an outer name, so every type is recorded.
    pub(super) fn declare_parameters<'a>(
        &mut self,
        params: impl Iterator<Item = (&'a str, &'a Type)>,
    ) {
        let until = self.strings.closes[self.cursor];
        for (name, ty) in params {
            self.strings
                .declare(name, self.cursor, until, type_word(ty));
        }
    }

    /// Record a local for the rest of its block.
    pub(super) fn declare_local(&mut self, name: &str, declared: Option<&Type>, value: &Expr) {
        let known = match declared {
            Some(ty) => type_word(ty),
            None if self.certainly_string(value) => Some("string".to_owned()),
            // `+` joins only names whose own initializer is a string.
            None => self.certain_type(value).filter(|word| word != "string"),
        };
        self.declare_known(name, known);
    }

    pub(super) fn declare_known(&mut self, name: &str, known: Option<String>) {
        if known.is_some() {
            let until = self.strings.closes[self.cursor];
            self.strings.declare(name, self.cursor, until, known);
        }
    }

    /// Whether this file introduces `name` as anything.
    pub(super) fn introduces(&self, name: &str) -> bool {
        self.strings.functions.contains_key(name)
    }

    pub(super) fn known_name(&self, name: &str) -> Option<&str> {
        self.strings.known(name, self.cursor)
    }

    /// The declared result of a call to a compiler function that returns a
    /// string or to a function of this file.
    pub(super) fn known_call(&self, name: &str) -> Option<&str> {
        if STRING_CALLS.contains(&name) {
            return Some("string");
        }
        self.strings.functions.get(name)?.as_deref()
    }

    /// `left op right`, with string `+` spelled as the call it means.
    pub(super) fn operation(&self, left: Expr, op: BinaryOp, right: Expr) -> Expr {
        let joins = op == BinaryOp::Add
            && self.in_function_body
            && (self.certainly_string(&left) || self.certainly_string(&right))
            && !certainly_scalar(&left)
            && !certainly_scalar(&right);
        if !joins {
            return lazy_run::pair(left, op, right);
        }
        Expr {
            span: left.span.merge(right.span),
            kind: ExprKind::Call {
                name: CONCAT.to_owned(),
                type_arguments: Vec::new(),
                args: vec![left, right],
            },
        }
    }

    fn certainly_string(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::String(_) => true,
            ExprKind::Var(name) => self.known_name(name) == Some("string"),
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } => type_arguments.is_empty() && self.known_call(name) == Some("string"),
            _ => false,
        }
    }
}

fn certainly_scalar(value: &Expr) -> bool {
    matches!(
        value.kind,
        ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::Bool(_)
            | ExprKind::Char(_)
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Binary { .. }
    )
}
