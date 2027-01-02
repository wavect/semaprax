//! Recursive prefix builders have separate frames from inactive atom arms.
use super::*;
impl Parser {
    #[inline(never)]
    pub(super) fn literal_atom(&self, token: Token) -> Result<Expr, Diagnostic> {
        let expression = match token.kind {
            TokenKind::Int(value) => Expr {
                kind: ExprKind::Int(value),
                span: token.span,
            },
            TokenKind::Int32(value) => Expr {
                kind: ExprKind::Int32(value),
                span: token.span,
            },
            TokenKind::Uint32(value) => Expr {
                kind: ExprKind::Uint32(value),
                span: token.span,
            },
            TokenKind::Char(value) => Expr {
                kind: ExprKind::Char(value),
                span: token.span,
            },
            TokenKind::Uint8(value) => Expr {
                kind: ExprKind::Uint8(value),
                span: token.span,
            },
            TokenKind::Usize(value) => Expr {
                kind: ExprKind::Usize(value),
                span: token.span,
            },
            TokenKind::String(value) => Expr {
                kind: ExprKind::String(value),
                span: token.span,
            },
            TokenKind::Float(literal) => Expr {
                kind: if literal.wide {
                    ExprKind::Float64(literal.value.to_bits())
                } else {
                    ExprKind::Float32((literal.value as f32).to_bits())
                },
                span: token.span,
            },
            _ => return Err(self.prefix_atom_rejection(&token)),
        };
        Ok(expression)
    }
    /// Typed Holes v1: `?` where an expression starts is a hole, named by an
    /// identifier that touches it. A hole takes no postfix operator, so the
    /// postfix `?` of an expression is never read as one.
    #[inline(never)]
    pub(super) fn hole_atom(&mut self, question: Span) -> Expr {
        let mut expression = Expr {
            kind: ExprKind::Var("?".to_owned()),
            span: question,
        };
        let name = match &self.current().kind {
            TokenKind::Ident(name) if self.current().span.start == question.end => name.clone(),
            _ => return expression,
        };
        expression.span = question.merge(self.bump().span);
        expression.kind = ExprKind::Var(format!("?{name}"));
        expression
    }
    /// Whether the cursor sits on `?name`: a `?` that an identifier touches.
    /// After an expression this starts the next item and is not the postfix
    /// `?`, which no identifier but `as` and `with` may follow.
    pub(super) fn at_named_hole(&self) -> bool {
        let question = self.current();
        question.kind == TokenKind::Question
            && self.tokens.get(self.cursor + 1).is_some_and(|next| {
                next.span.start == question.span.end
                    && matches!(&next.kind, TokenKind::Ident(word) if word != "as" && word != "with")
            })
    }
    #[inline(never)]
    pub(super) fn identifier_atom(
        &mut self,
        value: String,
        span: Span,
        allow_record_literals: bool,
    ) -> Result<Expr, Diagnostic> {
        match value.as_str() {
            "str" if self.adjacent_text_literal(span) => Ok(self.static_text_literal(span)),
            "true" | "false" => Ok(Expr {
                kind: ExprKind::Bool(value == "true"),
                span,
            }),
            "fn" => self.closure_expression(span),
            "if" => self.if_expression(span),
            "match" => self.match_atom(span),
            "yield" => self.yield_expression(span, allow_record_literals),
            "tasks" if allow_record_literals && self.at_task_scope() => self.task_scope(span),
            _ => self.ident_or_own_closure(value, span),
        }
    }
    #[inline(never)]
    pub(super) fn unary_atom(
        &mut self,
        token: Token,
        allow_record_literals: bool,
    ) -> Result<Expr, Diagnostic> {
        // `None` is `~`.
        let mut ops: Vec<(Option<UnaryOp>, crate::ast::Span)> = Vec::new();
        let mut current_token = token;
        let mut minimum = None;
        loop {
            let op = match current_token.kind {
                TokenKind::Minus => Some(UnaryOp::Neg),
                TokenKind::Bang => Some(UnaryOp::Not),
                _ => None,
            };
            if op == Some(UnaryOp::Neg) && self.at_signed_minimum() {
                minimum = Some(self.signed_minimum_literal(current_token.span)?);
                break;
            }
            ops.push((op, current_token.span));
            if matches!(
                self.current().kind,
                TokenKind::Minus | TokenKind::Bang | TokenKind::Tilde
            ) {
                current_token = self.bump().clone();
            } else {
                break;
            }
        }
        // Above every binary operator, and a cast applies to the negated value.
        let mut value = self.below(ops.len(), |parser| match minimum {
            Some(literal) => Ok(literal),
            None => parser.expression_with_record_literals(
                super::casts::UNARY_OPERAND,
                allow_record_literals,
            ),
        })?;
        for (op, span) in ops.into_iter().rev() {
            let new_span = span.merge(value.span);
            let Some(op) = op else {
                value = self.complement(value, new_span)?;
                continue;
            };
            if op == UnaryOp::Neg && matches!(value.kind, ExprKind::Usize(_)) {
                return Err(Diagnostic::error(
                    "SPX-T260",
                    "usize literals cannot be negative",
                    new_span,
                )
                .at_path(&self.path));
            }
            value = Expr {
                kind: ExprKind::Unary {
                    op,
                    value: Box::new(value),
                },
                span: new_span,
            };
        }
        Ok(value)
    }
    #[inline(never)]
    pub(super) fn parenthesized_atom(&mut self, start: Span) -> Result<Expr, Diagnostic> {
        let inner = self.expression(0)?;
        if self.at(&TokenKind::Comma) {
            return self.tuple_literal(start, inner);
        }
        let end = self
            .expect(&TokenKind::RParen, "`)` after expression")?
            .span;
        Ok(Expr {
            kind: inner.kind,
            span: start.merge(end),
        })
    }
}
