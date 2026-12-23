//! `v.push(x);` on a vector that may grow (`docs/METHOD-CALLS-V1.md`, "Push
//! grows"). `vec_push` itself fails when the capacity is used up, and a list
//! literal has room for its elements only, so `let mut v: Vec<i64> = [];`
//! followed by a push verified and then failed when it ran (#3020).
//!
//! A reserve may replace the backing allocation on every engine:
//! `vec_reserve_exact` where the element is a Copy scalar or a record of Copy
//! scalars, `vec_reserve_owned` where it is a `string` or a record of scalars
//! and texts. The statement reserves before it pushes, and only when the
//! vector is full:
//!
//! ```text
//! let d = {
//!     let full = if vec_len<T>(v) == vec_capacity<T>(v) {
//!         let n = vec_len<T>(v);
//!         v = vec_reserve_exact<T>(v, if n < 4096usize { n + 1usize } else { 8192usize - n });
//!         0
//!     } else {
//!         0
//!     };
//!     v = vec_push<T>(v, x);
//!     0
//! };
//! ```
//!
//! A full vector of `n` elements gets room for `2n + 1`, so `k` pushes copy
//! fewer than `2k` elements in all. From 4096 elements on the room is the
//! limit of 8192 itself, and the push after the 8192nd element fails with
//! `semaprax.vec.v1` code 1 as `vec_push` always did. Any other element (a
//! nested vector, `Bytes`, a record of another file) has no reserve that every
//! place admits, so such a vector keeps the plain `v = vec_push<T>(v, x);`.

use crate::ast::{BinaryOp, Expr, ExprKind, LetSyntax, Statement, Type};
use crate::lexer::{Token, TokenKind};
use crate::vec_ops::{
    CAPACITY_NAME, LEN_NAME, MAX_CAPACITY, RESERVE_EXACT_NAME, RESERVE_OWNED_NAME,
};

use super::super::{casts, lazy_run::pair, Parser};
use super::call;

fn word(tokens: &[Token], index: usize) -> Option<&str> {
    match tokens.get(index).map(|token| &token.kind) {
        Some(TokenKind::Ident(word)) => Some(word.as_str()),
        _ => None,
    }
}

impl Parser {
    /// The reserve of a vector of `element`, where it has one: of a Copy
    /// scalar, a `string`, or a record of this file whose every field is one
    /// of the two.
    pub(in crate::parser) fn reserve_of(&self, element: &Type) -> Option<&'static str> {
        match element {
            Type::String => Some(RESERVE_OWNED_NAME),
            Type::Named { name, arguments } if arguments.is_empty() => self.record_reserve(name),
            scalar => casts::is_scalar(scalar).then_some(RESERVE_EXACT_NAME),
        }
    }

    /// Whether the nearest `let` of `name` before the cursor is a `let mut`.
    /// A push onto any other name is refused once, as the plain assignment.
    pub(in crate::parser) fn is_mutable_local(&self, name: &str) -> bool {
        let word = |index: usize| word(&self.tokens, index);
        (2..self.cursor.min(self.tokens.len()))
            .rev()
            .find(|index| {
                word(*index) == Some(name)
                    && (word(index - 1) == Some("let") || word(index - 1) == Some("mut"))
            })
            .is_some_and(|index| word(index - 1) == Some("mut") && word(index - 2) == Some("let"))
    }

    /// The reserve of a vector of the record `name` of this file. Every `:`
    /// of its body is followed by a scalar word or `string` and then by `,`
    /// or `}`; one `string` makes the record an owned element.
    fn record_reserve(&self, name: &str) -> Option<&'static str> {
        let word = |index: usize| word(&self.tokens, index);
        let open = (2..self.tokens.len()).find(|index| {
            self.tokens[*index].kind == TokenKind::LBrace
                && word(index - 1) == Some(name)
                && word(index - 2) == Some("record")
        })?;
        let (mut fields, mut reserve) = (0usize, RESERVE_EXACT_NAME);
        for index in open + 1..self.tokens.len() {
            match self.tokens[index].kind {
                TokenKind::RBrace => return (fields > 0).then_some(reserve),
                TokenKind::Colon => {
                    let ends = matches!(
                        self.tokens.get(index + 2).map(|token| &token.kind),
                        Some(TokenKind::Comma | TokenKind::RBrace)
                    );
                    match word(index + 1) {
                        Some("string") if ends => reserve = RESERVE_OWNED_NAME,
                        Some(ty) if ends && casts::scalar_word(ty).is_some() => {}
                        _ => return None,
                    }
                    fields += 1;
                }
                TokenKind::LBrace | TokenKind::Eof => return None,
                _ => {}
            }
        }
        None
    }

    /// The statement of the module comment around `push`, which is
    /// `target = vec_push<element>(target, x);`.
    pub(in crate::parser) fn growing_push(
        &mut self,
        target: &str,
        receiver: &Expr,
        element: &Type,
        reserve: &str,
        push: Statement,
    ) -> Statement {
        let span = receiver.span;
        let of = |kind: ExprKind| Expr { kind, span };
        let name = |name: &str| of(ExprKind::Var(name.to_owned()));
        let count = |count: u64| of(ExprKind::Usize(count));
        let block = |statements: Vec<Statement>, tail: Expr| {
            of(ExprKind::Block {
                statements,
                tail: Box::new(tail),
            })
        };
        let choose = |condition: Expr, then: Expr, other: Expr| {
            of(ExprKind::If {
                condition: Box::new(condition),
                then_branch: Box::new(then),
                else_branch: Box::new(other),
            })
        };
        let vector = |operation: &str, mut args: Vec<Expr>| {
            args.insert(0, receiver.clone());
            call(operation, vec![element.clone()], args, span)
        };
        let bind = |name: &str, value: Expr| Statement::Let {
            syntax: LetSyntax::Authored,
            name: name.to_owned(),
            name_span: span,
            mutable: false,
            declared: None,
            value,
            span,
        };
        let (length, full, done) = (
            self.discard_name(),
            self.discard_name(),
            self.discard_name(),
        );
        let additional = choose(
            pair(name(&length), BinaryOp::Lt, count(MAX_CAPACITY / 2)),
            block(Vec::new(), pair(name(&length), BinaryOp::Add, count(1))),
            block(
                Vec::new(),
                pair(count(MAX_CAPACITY), BinaryOp::Sub, name(&length)),
            ),
        );
        let grow = Statement::Assign {
            name: target.to_owned(),
            name_span: span,
            field: None,
            value: vector(reserve, vec![additional]),
            span,
        };
        let room = choose(
            pair(
                vector(LEN_NAME, Vec::new()),
                BinaryOp::Eq,
                vector(CAPACITY_NAME, Vec::new()),
            ),
            block(
                vec![bind(&length, vector(LEN_NAME, Vec::new())), grow],
                of(ExprKind::Int(0)),
            ),
            block(Vec::new(), of(ExprKind::Int(0))),
        );
        bind(
            &done,
            block(vec![bind(&full, room), push], of(ExprKind::Int(0))),
        )
    }
}
