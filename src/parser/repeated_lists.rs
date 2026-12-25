//! `[0; 25]`, `[""; n]` and `[[0; width]; height]`
//! (`docs/LIST-SYNTAX-V1.md`, a list of equal elements).
//!
//! ```text
//! [0; 25]               vec_filled_i64(0, 25usize)
//! [""; n]               vec_filled_string("", usize_from_i64(n))
//! [[false; w]; h]       vec_filled_rows_bool(false, …w…, …h…)
//! ```
//!
//! The value is evaluated once, then the count. `[0u8; 8]` stays the byte array.

use crate::ast::{Expr, ExprKind, Span, Type};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::text_spellings::filled;
use super::Parser;

const HELP: &str = "a list repeats a scalar that is an `i64`, `f64`, `bool`, `char` or `usize`, a \
                    text, a list of such scalars other than `usize`, or an `Option` of such a \
                    scalar where the list is declared: `[0; n]`, `[\"\"; n]`, `[[0; width]; \
                    height]`, `let mut memo: Vec<Option<i64>> = [None; n];`; fill any other list \
                    in a loop: `let mut rows: Vec<Row> = [];` and `for _ in 0..n { rows.push(Row \
                    { … }); }`";

impl Parser {
    /// The value of `let mut rows: Vec<Vec<S>> = [];`, whose `]` was consumed,
    /// where the file pushes onto `rows`: no reserve makes room for a list of
    /// lists, so it has the room of the largest one from the start. The same
    /// holds for `rows = [];`, which starts the list again.
    pub(super) fn roomy_rows(&self, element: &Type, span: Span) -> Option<Expr> {
        if !crate::vec_ops::ast_copy_vec(element) {
            return None;
        }
        let word = |index: usize| match self.tokens.get(index).map(|token| &token.kind) {
            Some(TokenKind::Ident(word)) => Some(word.as_str()),
            _ => None,
        };
        let equals = self.cursor.checked_sub(3)?;
        if self.tokens[equals].kind != TokenKind::Eq {
            return None;
        }
        let assigned = equals >= 2
            && matches!(
                self.tokens[equals - 2].kind,
                TokenKind::Semicolon | TokenKind::LBrace | TokenKind::RBrace
            );
        let (name, from) = if assigned {
            (word(equals - 1)?, 0)
        } else {
            let start = (1..equals)
                .rev()
                .take_while(|index| self.tokens[*index].kind != TokenKind::Semicolon)
                .find(|index| word(*index) == Some("mut") && word(index - 1) == Some("let"))?;
            (word(start + 1)?, self.cursor)
        };
        let pushed = (from..self.tokens.len()).any(|index| {
            word(index) == Some(name)
                && self.tokens.get(index + 1).map(|token| &token.kind) == Some(&TokenKind::Dot)
                && word(index + 2) == Some("push")
        });
        pushed.then(|| Expr {
            span,
            kind: ExprKind::Call {
                name: crate::vec_ops::WITH_CAPACITY_NAME.to_owned(),
                type_arguments: vec![element.clone()],
                args: vec![Expr {
                    kind: ExprKind::Usize(crate::vec_ops::MAX_CAPACITY),
                    span,
                }],
            },
        })
    }

    /// `value` where a `usize` belongs: an `i64` is converted, which fails for
    /// a negative one.
    pub(super) fn as_size(&self, mut value: Expr) -> Expr {
        super::inferred::count(&mut value);
        if self.scalar_type(&value) != Some(Type::I64) {
            return value;
        }
        Expr {
            span: value.span,
            kind: ExprKind::Call {
                name: "usize_from_i64".to_owned(),
                type_arguments: Vec::new(),
                args: vec![value],
            },
        }
    }

    /// The rest of `[item; count]` with the cursor on its `;`.
    pub(super) fn repeated_list(
        &mut self,
        start: Span,
        mut item: Expr,
        expected: Option<Type>,
    ) -> Result<Expr, Diagnostic> {
        self.bump();
        let count = self.expression(0)?;
        let count = self.as_size(count);
        let end = self
            .expect(&TokenKind::RBracket, "`]` after repeated list literal")?
            .span;
        let span = start.merge(end);
        let inner = item.span;
        let row = match &mut item.kind {
            ExprKind::Call { name, args, .. } if args.len() == 2 => {
                filled::rows(name).map(|rows| {
                    // The rows make their lists: the function of one list is
                    // not called, and a written `vec_filled_rows_i64(…)` is
                    // the same program.
                    self.strings.text_methods.unread(name, inner);
                    (rows, std::mem::take(args))
                })
            }
            _ => None,
        };
        let (name, mut args) = match row {
            Some(row) => row,
            None => {
                // Only a literal that ends its place can be the declared value.
                let ends = matches!(
                    self.current().kind,
                    TokenKind::Semicolon | TokenKind::RBrace
                );
                if ends && expected == Some(Type::Usize) {
                    super::inferred::count(&mut item);
                }
                // `[None; n]` shows no element: the declared `Option<S>` is it.
                let declared = expected.filter(|ty| {
                    ends && matches!(ty, Type::Named { name, .. } if name == "Option")
                });
                let element = match declared {
                    Some(declared) => Some(declared),
                    None => self.shown_value(&item),
                };
                let Some((name, _)) = element.as_ref().and_then(filled::of) else {
                    let refusal = Diagnostic::error(
                        "SPX-T262",
                        "the source shows no element type that `[value; count]` repeats",
                        item.span,
                    )
                    .at_path(&self.path);
                    // A case of a variant: the loop that fills the list.
                    return Err(match &item.kind {
                        ExprKind::ConstructVariant { type_name, .. } => refusal.with_help(format!(
                            "a list repeats no case of a variant: fill it in a loop, `let \
                                 mut list: Vec<{type_name}> = [];` and `for _ in 0..n {{ \
                                 list.push(…); }}`; `[None; n]` fills a declared \
                                 `Vec<Option<i64>>`"
                        )),
                        _ => refusal.with_help(HELP),
                    });
                };
                (name, vec![item])
            }
        };
        args.push(count);
        self.strings.text_methods.read(name, span);
        Ok(Expr {
            kind: ExprKind::Call {
                name: name.to_owned(),
                type_arguments: Vec::new(),
                args,
            },
            span,
        })
    }
}
