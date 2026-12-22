//! `a + b` over strings: parse-level spelling of `string_concat(a, b)`.
//!
//! `+` never had a string meaning, so the rewrite applies only where an operand
//! is certainly a `string` from what the source spells: a literal, a call whose
//! declared result is `string`, or a name declared as one. No accepted program
//! changes meaning. Contracts keep the operator refusal, because concatenation
//! allocates and consumes.

use std::collections::{BTreeMap, BTreeSet};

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

const VIEW_CALLS: [&str; 2] = ["string_as_str", "vec_str_at"];

/// What the source certainly declares a name or value to be.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Text {
    /// An owned `string`.
    Owned,
    /// A `borrow str` view.
    View,
}

/// The token range in which a declared name is, or is not, text.
struct Scope {
    from: usize,
    until: usize,
    text: Option<Text>,
}

/// What a file declares about strings, keyed by token positions so a parse that
/// rewinds the cursor sees the same facts.
#[derive(Default)]
pub(super) struct Strings {
    /// Functions of this file that return `string` under every declaration.
    functions: BTreeSet<String>,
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
        let mut functions = BTreeSet::new();
        let mut other = BTreeSet::new();
        for index in 0..tokens.len() {
            let Some(name) = word(index) else { continue };
            let before = index.checked_sub(1).and_then(word);
            if before == Some("fn") {
                if returns_string(tokens, index + 1) {
                    functions.insert(name.to_owned());
                } else {
                    other.insert(name.to_owned());
                }
            } else if matches!(before, Some("let" | "mut" | "as"))
                || tokens
                    .get(index + 1)
                    .is_some_and(|token| token.kind == TokenKind::Colon)
            {
                other.insert(name.to_owned());
            }
        }
        functions.retain(|name| !other.contains(name));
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

    fn declare(&mut self, name: &str, from: usize, until: usize, text: Option<Text>) {
        self.names
            .entry(name.to_owned())
            .or_default()
            .push(Scope { from, until, text });
    }

    fn text(&self, name: &str, cursor: usize) -> Option<Text> {
        self.names
            .get(name)?
            .iter()
            .filter(|scope| scope.from <= cursor && cursor <= scope.until)
            .max_by_key(|scope| scope.from)?
            .text
    }
}

/// Whether the signature after a function name is `(…) -> string`.
fn returns_string(tokens: &[Token], open: usize) -> bool {
    if tokens.get(open).map(|token| &token.kind) != Some(&TokenKind::LParen) {
        return false;
    }
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => {
                depth -= 1;
                if depth == 0 {
                    return tokens.get(index + 1).map(|token| &token.kind)
                        == Some(&TokenKind::Arrow)
                        && matches!(
                            tokens.get(index + 2).map(|token| &token.kind),
                            Some(TokenKind::Ident(word)) if word == "string"
                        );
                }
            }
            TokenKind::LBrace | TokenKind::RBrace | TokenKind::Eof => return false,
            _ => {}
        }
    }
    false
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
                .declare(name, self.cursor, until, declared_text(ty));
        }
    }

    /// Record a local for the rest of its block.
    pub(super) fn declare_local(&mut self, name: &str, declared: Option<&Type>, value: &Expr) {
        let text = match declared {
            Some(ty) => declared_text(ty),
            None => self.certain_text(value),
        };
        if text.is_some() {
            let until = self.strings.closes[self.cursor];
            self.strings.declare(name, self.cursor, until, text);
        }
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
        self.certain_text(value) == Some(Text::Owned)
    }

    /// The text `value` certainly is from what the source spells.
    pub(super) fn certain_text(&self, value: &Expr) -> Option<Text> {
        match &value.kind {
            ExprKind::String(_) => Some(Text::Owned),
            ExprKind::BorrowedUtf8Literal(_) => Some(Text::View),
            ExprKind::Var(name) => self.strings.text(name, self.cursor),
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } if type_arguments.is_empty() => {
                if VIEW_CALLS.contains(&name.as_str()) {
                    Some(Text::View)
                } else {
                    (STRING_CALLS.contains(&name.as_str()) || self.strings.functions.contains(name))
                        .then_some(Text::Owned)
                }
            }
            _ => None,
        }
    }
}

fn declared_text(ty: &Type) -> Option<Text> {
    match ty {
        Type::String => Some(Text::Owned),
        Type::Str => Some(Text::View),
        _ => None,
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
