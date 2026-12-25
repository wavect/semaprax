//! `v.push(x);` on a vector that may grow (`docs/METHOD-CALLS-V1.md`, "Push
//! grows"). `vec_push` itself fails when the capacity is used up, and a list
//! literal has room for its elements only, so `let mut v: Vec<i64> = [];`
//! followed by a push verified and then failed when it ran (#3020).
//!
//! A reserve may replace the backing allocation on every engine:
//! `vec_reserve_exact` where the element is a Copy scalar or a record of Copy
//! scalars, `vec_reserve_owned` where it is a `string`, a vector of scalars or a
//! record of scalars, texts and such vectors. The statement reserves before it
//! pushes, and only when the vector is full:
//!
//! ```text
//! let d = {
//!     let full = if vec_len<T>(v) == vec_capacity<T>(v) {
//!         let n = vec_len<T>(v);
//!         v = vec_reserve_exact<T>(v, if n < HALFusize { n + 1usize } else { LIMITusize - n });
//!         0
//!     } else {
//!         0
//!     };
//!     v = vec_push<T>(v, x);
//!     0
//! };
//! ```
//!
//! `LIMIT` is what a vector of the element holds (`vec_ops::element_limit`,
//! 16777216 scalars or 1048576 texts over all fields; 8192 vectors, over all
//! fields that own something) and `HALF` half of it. A full vector of `n`
//! elements gets room for `2n + 1`, so `k` pushes copy fewer than `2k` elements
//! in all. From `HALF` elements on the room is the limit
//! itself, and the push after the last element that fits fails with
//! `semaprax.vec.v1` code 1 as `vec_push` always did. Any other element
//! (`Bytes`, a record of another file) has no reserve that every place admits,
//! so such a vector keeps the plain `v = vec_push<T>(v, x);`.

use crate::ast::{BinaryOp, Expr, ExprKind, LetSyntax, Statement, Type};
use crate::lexer::{Token, TokenKind};
use crate::vec_ops::{
    ast_copy_vec, element_limit, CAPACITY_NAME, LEN_NAME, MAX_CAPACITY, RESERVE_EXACT_NAME,
    RESERVE_OWNED_NAME,
};

use super::super::{casts, lazy_run::pair, Parser};
use super::call;

fn word(tokens: &[Token], index: usize) -> Option<&str> {
    match tokens.get(index).map(|token| &token.kind) {
        Some(TokenKind::Ident(word)) => Some(word.as_str()),
        _ => None,
    }
}

/// How a vector makes room: the reserve of its element, and the most elements
/// it can have room for.
#[derive(Clone, Copy)]
pub(in crate::parser) struct Reserve {
    pub(in crate::parser) name: &'static str,
    pub(in crate::parser) limit: u64,
}

/// The reserve of rows with so many scalar and text fields.
fn record_room(scalars: u64, texts: u64) -> Reserve {
    Reserve {
        name: if texts > 0 {
            RESERVE_OWNED_NAME
        } else {
            RESERVE_EXACT_NAME
        },
        limit: element_limit(scalars, texts),
    }
}

/// The reserve of rows that own a vector (`owned_leaf_collection`,
/// `contract_capacity`): with so many scalar fields, and so many that own a
/// text or a vector.
fn vector_room(scalars: u64, owned: u64) -> Reserve {
    Reserve {
        name: RESERVE_OWNED_NAME,
        limit: MAX_CAPACITY / scalars.max(owned).max(1),
    }
}

impl Parser {
    /// The reserve of a vector of `element`, where it has one: of a Copy
    /// scalar, a `string`, a vector of scalars, or a record of this file whose
    /// every field is one of the three.
    pub(in crate::parser) fn reserve_of(&self, element: &Type) -> Option<Reserve> {
        match element {
            Type::String => Some(Reserve {
                name: RESERVE_OWNED_NAME,
                limit: element_limit(0, 1),
            }),
            row if ast_copy_vec(row) => Some(vector_room(0, 1)),
            Type::Named { name, arguments } if arguments.is_empty() => self.record_reserve(name),
            // `Option<S>` of a scalar: the case and the value (#3055).
            Type::Named { name, arguments }
                if name == "Option"
                    && crate::hir::copy_record_collection::VARIANT_ROWS
                    && matches!(arguments.as_slice(), [scalar] if casts::is_scalar(scalar)) =>
            {
                Some(record_room(2, 0))
            }
            scalar => casts::is_scalar(scalar).then_some(Reserve {
                name: RESERVE_EXACT_NAME,
                limit: element_limit(1, 0),
            }),
        }
    }

    /// Whether the nearest `let` of `name` before the cursor is a `let mut`, or
    /// `name` is an `own` parameter, whose mutable copy the body assigns
    /// (`inferred::Pass::parameter_copies`). A push onto any other name is
    /// refused once, as the plain assignment.
    pub(in crate::parser) fn is_mutable_local(&self, name: &str) -> bool {
        let word = |index: usize| word(&self.tokens, index);
        let owned = |index: usize| {
            self.tokens.get(index + 1).map(|token| &token.kind) == Some(&TokenKind::Colon)
                && word(index + 2) == Some("own")
        };
        (2..self.cursor.min(self.tokens.len()))
            .rev()
            .find(|index| {
                word(*index) == Some(name)
                    && (matches!(word(index - 1), Some("let" | "mut")) || owned(*index))
            })
            .is_some_and(|index| {
                owned(index) || (word(index - 1) == Some("mut") && word(index - 2) == Some("let"))
            })
    }

    /// Whether a push onto the rows `name` may make room: always, but for a
    /// tuple only where the list was a literal and no call reserves for that
    /// tuple. Every other push of a tuple was accepted without room of its own.
    pub(in crate::parser) fn room_is_open(&self, name: &str, element: &Type) -> bool {
        let Type::Named { name: row, .. } = element else {
            return true;
        };
        // A file in canonical text declares the record of a tuple.
        if !super::super::tuples::is_name(row) || self.record_opens(row).is_some() {
            return true;
        }
        let word = |index: usize| word(&self.tokens, index);
        let reserves = (2..self.tokens.len()).any(|index| {
            word(index) == Some(row.as_str())
                && matches!(
                    word(index - 2),
                    Some(RESERVE_EXACT_NAME | RESERVE_OWNED_NAME)
                )
        });
        let bound = (2..self.cursor.min(self.tokens.len()))
            .rev()
            .find(|index| word(*index) == Some(name) && word(index - 1) == Some("mut"));
        let literal = bound.is_some_and(|bound| {
            let equals = (bound..self.tokens.len()).find(|index| {
                matches!(
                    self.tokens[*index].kind,
                    TokenKind::Eq | TokenKind::Semicolon
                )
            });
            equals.is_some_and(|at| {
                self.tokens[at].kind == TokenKind::Eq
                    && self.tokens.get(at + 1).map(|token| &token.kind)
                        == Some(&TokenKind::LBracket)
            })
        });
        literal && !reserves
    }

    /// The reserve of a vector of the tuple or record `name` of this file. Every `:`
    /// of its body is followed by a scalar word, `string` or `Vec` of a scalar
    /// word and then by `,` or `}`; one of the last two makes the record an
    /// owned element.
    fn record_reserve(&self, name: &str) -> Option<Reserve> {
        if let Some(parts) = super::super::tuples::parts(name) {
            let texts = parts.iter().filter(|(_, ty)| *ty == Type::String).count() as u64;
            let scalars = parts.iter().filter(|(_, ty)| casts::is_scalar(ty)).count() as u64;
            return (scalars + texts == parts.len() as u64).then(|| record_room(scalars, texts));
        }
        let word = |index: usize| word(&self.tokens, index);
        if let Some(room) = self.variant_reserve(name) {
            return Some(room);
        }
        let open = (2..self.tokens.len()).find(|index| {
            self.tokens[*index].kind == TokenKind::LBrace
                && word(index - 1) == Some(name)
                && word(index - 2) == Some("record")
        })?;
        let kind = |index: usize| self.tokens.get(index).map(|token| &token.kind);
        let ends = |index: usize| matches!(kind(index), Some(TokenKind::Comma | TokenKind::RBrace));
        let (mut scalars, mut texts, mut vectors) = (0u64, 0u64, 0u64);
        for index in open + 1..self.tokens.len() {
            match self.tokens[index].kind {
                TokenKind::RBrace => {
                    return match vectors {
                        0 => (scalars + texts > 0).then(|| record_room(scalars, texts)),
                        _ => Some(vector_room(scalars, texts + vectors)),
                    }
                }
                TokenKind::Colon => {
                    let scalar = |index: usize| {
                        word(index).is_some_and(|ty| casts::scalar_word(ty).is_some())
                    };
                    // A vector of texts, or of a record of this file with scalar
                    // fields only or with texts beside them.
                    let copied = |index: usize| {
                        word(index).is_some_and(|row| {
                            let row = match row {
                                "string" => Type::String,
                                row if row == name => return false,
                                row => Type::Named {
                                    name: row.to_owned(),
                                    arguments: Vec::new(),
                                },
                            };
                            self.text_row(&row)
                                || crate::hir::owned_leaf_collection::RECORD_ROWS
                                    && self.element_owns(&row) == Some(false)
                        })
                    };
                    match word(index + 1) {
                        Some("string") if ends(index + 2) => texts += 1,
                        Some(_) if ends(index + 2) && scalar(index + 1) => scalars += 1,
                        Some("Vec")
                            if kind(index + 2) == Some(&TokenKind::Lt)
                                && (scalar(index + 3) || copied(index + 3))
                                && kind(index + 4) == Some(&TokenKind::Gt)
                                && ends(index + 5) =>
                        {
                            vectors += 1
                        }
                        _ => return None,
                    }
                }
                TokenKind::LBrace | TokenKind::Eof => return None,
                _ => {}
            }
        }
        None
    }

    /// The reserve of a vector of the variant `name` of this file (#3055):
    /// every payload is a scalar word followed by `,` or `}`, and the case and
    /// all payloads are at most 8 words, the row that
    /// `hir::copy_record_collection::variant_cases` admits.
    fn variant_reserve(&self, name: &str) -> Option<Reserve> {
        if !crate::hir::copy_record_collection::VARIANT_ROWS {
            return None;
        }
        let word = |index: usize| word(&self.tokens, index);
        let open = (2..self.tokens.len()).find(|index| {
            self.tokens[*index].kind == TokenKind::LBrace
                && word(index - 1) == Some(name)
                && word(index - 2) == Some("variant")
        })?;
        let (mut depth, mut scalars) = (1usize, 0u64);
        for index in open + 1..self.tokens.len() {
            match self.tokens[index].kind {
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        let words = scalars + 1;
                        return (words <= crate::hir::copy_record_collection::MAX_FIELDS as u64)
                            .then(|| record_room(words, 0));
                    }
                }
                TokenKind::Colon => {
                    let ends = matches!(
                        self.tokens.get(index + 2).map(|token| &token.kind),
                        Some(TokenKind::Comma | TokenKind::RBrace)
                    );
                    match word(index + 1) {
                        // A scalar, or a node of the variant itself.
                        Some(ty) if ends && (casts::scalar_word(ty).is_some() || ty == name) => {
                            scalars += 1
                        }
                        _ => return None,
                    }
                }
                TokenKind::Eof => return None,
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
        reserve: Reserve,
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
            pair(name(&length), BinaryOp::Lt, count(reserve.limit / 2)),
            block(Vec::new(), pair(name(&length), BinaryOp::Add, count(1))),
            block(
                Vec::new(),
                pair(count(reserve.limit), BinaryOp::Sub, name(&length)),
            ),
        );
        let grow = Statement::Assign {
            name: target.to_owned(),
            name_span: span,
            field: None,
            value: vector(reserve.name, vec![additional]),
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
