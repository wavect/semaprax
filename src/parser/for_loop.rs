//! Parsing the bounded traversal spellings and the range `for` normalization.
//!
//! `for i in a..b { body }` is parse-level sugar for three ordinary statements
//! that every later stage already admits:
//!
//! ```text
//! let mut _if1 = a;
//! let _if2 = b;
//! while _if1 < _if2 { let i = _if1; _if1 = _if1 + 1; body }
//! ```
//!
//! Both bounds are evaluated once, left to right. The counter advances before
//! the body, so `continue` cannot skip the step, and it cannot overflow because
//! it is below the limit when it advances. `a..=b` is `a..b + 1`.

use crate::ast::{
    BinaryOp, Expr, ExprKind, LetSyntax, Span, Statement, TraversalIndex, Type, UnaryOp,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::bit_operators::Compound;

use super::Parser;

/// Append one parsed `for` to its block: one traversal statement, or the three
/// statements of a normalized range loop.
pub(super) fn parse(
    parser: &mut Parser,
    statements: &mut Vec<Statement>,
) -> Result<(), Diagnostic> {
    let start = parser.keyword("for")?.span;
    let consuming = parser.at_keyword("own");
    let borrowing = !consuming && parser.at_keyword("borrow");
    if consuming || borrowing {
        parser.bump();
    }
    if !consuming && !borrowing && parser.at(&TokenKind::LParen) {
        let items = parser.entry_pattern()?;
        parser.keyword("in")?;
        let values = parser.expression_with_record_literals(0, false)?;
        let Some(map) = parser.traversed_map(&values) else {
            return Err(Diagnostic::error(
                "SPX-T284",
                "`for (key, value)` visits a named map whose type is declared",
                values.span,
            )
            .at_path(&parser.path)
            .with_help(
                "bind the map first: `let entries: Map<K, V> = …;`; count positions of a list \
                 with `for i in 0usize..vec_len<T>(items)` and read `items[i]`",
            ));
        };
        return parser.map_for(statements, start, &items, map, &values);
    }
    let (item, item_span) = parser.ident("loop item binding")?;
    let index = if borrowing && parser.at_keyword("at") {
        parser.bump();
        let (name, span) = parser.ident("traversal index binding")?;
        Some(TraversalIndex { name, span })
    } else {
        None
    };
    parser.keyword("in")?;
    let values = parser.expression_with_record_literals(0, false)?;
    if !consuming && !borrowing && parser.at_range_dots() {
        parser.bump();
        parser.bump();
        return range(parser, statements, start, (item, item_span), values);
    }
    if !consuming && !borrowing {
        if let Some(text) = parser.certain_text(&values) {
            return super::text_for::parse(
                parser,
                statements,
                start,
                (item, item_span),
                values,
                text,
            );
        }
    }
    if !consuming && !borrowing {
        if let Some(map) = parser.traversed_map(&values) {
            return parser.map_for(statements, start, &[(item, item_span)], map, &values);
        }
    }
    if !consuming && !borrowing && super::vec_for::admits(parser, &values) {
        return super::vec_for::parse(parser, statements, start, (item, item_span), values);
    }
    // A cast names the binder: the traversal index counts in `usize` and an
    // item of a declared scalar vector has its element type.
    let element = match &values.kind {
        ExprKind::Var(name) if !consuming => parser
            .strings
            .element(name, parser.cursor)
            .filter(|ty| super::casts::is_scalar(ty))
            .cloned(),
        _ => None,
    };
    let binders = element
        .as_ref()
        .map(|ty| (item.as_str(), ty))
        .into_iter()
        .chain(
            index
                .as_ref()
                .map(|index| (index.name.as_str(), &Type::Usize)),
        );
    parser.declare_parameters(binders);
    let body = parser.loop_body("`for` body")?;
    // Records are lent, never copied out of their vector: `for item in items`
    // over a declared record vector is the scoped row traversal.
    let borrowing = borrowing || !consuming && lends_rows(parser, &values);
    let span = start.merge(body.span);
    statements.push(if consuming {
        Statement::ForOwn {
            item,
            item_span,
            values: Box::new(values),
            body: Box::new(body),
            span,
        }
    } else if borrowing {
        Statement::ForBorrow {
            item,
            item_span,
            index,
            values: Box::new(values),
            body: Box::new(body),
            span,
        }
    } else {
        Statement::For {
            item,
            item_span,
            values: Box::new(values),
            body: Box::new(body),
            span,
        }
    });
    Ok(())
}

fn range(
    parser: &mut Parser,
    statements: &mut Vec<Statement>,
    start: Span,
    (item, item_span): (String, Span),
    first: Expr,
) -> Result<(), Diagnostic> {
    let inclusive = parser.take(&TokenKind::Eq);
    let mut limit = parser.expression_with_record_literals(0, false)?;
    // `0..values.len()`: a literal bound takes the other bound's `usize`.
    let mut first = first;
    let usize_bound =
        |parser: &Parser, value: &Expr| parser.scalar_type(value) == Some(Type::Usize);
    if usize_bound(parser, &limit) {
        super::inferred::count(&mut first);
    } else if usize_bound(parser, &first) {
        super::inferred::count(&mut limit);
    }
    let counter_name = parser.discard_name();
    let limit_name = parser.discard_name();
    let (first_span, limit_span) = (first.span, limit.span);
    // The step takes the literal type a bound spells, negated or not; other
    // bounds are `i64`.
    let step = [&first.kind, &limit.kind]
        .into_iter()
        .map(|bound| match bound {
            ExprKind::Unary {
                op: UnaryOp::Neg,
                value,
            } => &value.kind,
            _ => bound,
        })
        .find_map(|bound| match bound {
            ExprKind::Usize(_) => Some(ExprKind::Usize(1)),
            ExprKind::Int32(_) => Some(ExprKind::Int32(1)),
            ExprKind::Uint8(_) => Some(ExprKind::Uint8(1)),
            _ => None,
        })
        .unwrap_or(ExprKind::Int(1));
    if inclusive {
        limit = after(limit, &step).map_err(|span| {
            Diagnostic::error(
                "SPX-P105",
                "an inclusive range cannot end at the largest value of its type",
                span,
            )
            .at_path(&parser.path)
            .with_help("use a `while` loop that ends with `break`")
        })?;
    }
    let counted = match step {
        ExprKind::Usize(_) => Type::Usize,
        ExprKind::Int32(_) => Type::I32,
        ExprKind::Uint8(_) => Type::U8,
        _ => Type::I64,
    };
    parser.declare_parameters(std::iter::once((item.as_str(), &counted)));
    let mut body = parser.loop_body("`for` body")?;
    let span = start.merge(body.span);
    let var = |name: &str, span| Expr {
        kind: ExprKind::Var(name.to_owned()),
        span,
    };
    let binding = |name: &str, name_span, mutable, value| Statement::Let {
        syntax: LetSyntax::RangeFor,
        name: name.to_owned(),
        name_span,
        mutable,
        declared: None,
        value,
        span,
    };
    let ExprKind::Block {
        statements: items, ..
    } = &mut body.kind
    else {
        unreachable!("loop bodies always parse as blocks");
    };
    let advance = Statement::Assign {
        name: counter_name.clone(),
        name_span: first_span,
        field: None,
        value: binary(
            BinaryOp::Add,
            var(&counter_name, first_span),
            Expr {
                kind: step,
                span: first_span,
            },
        ),
        span,
    };
    let current = binding(&item, item_span, false, var(&counter_name, first_span));
    items.splice(0..0, [current, advance]);
    let condition = binary(
        BinaryOp::Lt,
        var(&counter_name, first_span),
        var(&limit_name, limit_span),
    );
    statements.push(binding(&counter_name, first_span, true, first));
    statements.push(binding(&limit_name, limit_span, false, limit));
    statements.push(Statement::While {
        condition: Box::new(condition),
        body: Box::new(body),
        span,
    });
    Ok(())
}

/// Whether `values` is a name the source declares as a `Vec` of one plain
/// nominal type. A nominal that is not an admitted record gets the same
/// refusal under either traversal.
fn lends_rows(parser: &Parser, values: &Expr) -> bool {
    matches!(&values.kind, ExprKind::Var(name)
        if matches!(parser.strings.element(name, parser.cursor),
            Some(Type::Named { arguments, .. }) if arguments.is_empty()))
}

/// `limit + 1`, folded for a literal. The sum of any other limit is checked
/// when the loop starts.
fn after(limit: Expr, step: &ExprKind) -> Result<Expr, Span> {
    let span = limit.span;
    // `MIN + 1` in the spelling its canonical text reads back.
    let negative = |magnitude| ExprKind::Unary {
        op: UnaryOp::Neg,
        value: Box::new(Expr {
            kind: magnitude,
            span,
        }),
    };
    let kind = match &limit.kind {
        ExprKind::Int(i64::MIN) => Some(negative(ExprKind::Int(i64::MAX))),
        ExprKind::Int32(i32::MIN) => Some(negative(ExprKind::Int32(i32::MAX))),
        ExprKind::Int(value) => value.checked_add(1).map(ExprKind::Int),
        ExprKind::Int32(value) => value.checked_add(1).map(ExprKind::Int32),
        ExprKind::Usize(value) => value.checked_add(1).map(ExprKind::Usize),
        ExprKind::Uint8(value) => value.checked_add(1).map(ExprKind::Uint8),
        _ => {
            let one = Expr {
                kind: step.clone(),
                span,
            };
            return Ok(binary(BinaryOp::Add, limit, one));
        }
    };
    kind.map(|kind| Expr { kind, span }).ok_or(span)
}

pub(super) fn binary(op: BinaryOp, left: Expr, right: Expr) -> Expr {
    Expr {
        span: left.span.merge(right.span),
        kind: ExprKind::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
        },
    }
}

impl Parser {
    /// `..` lexes as two dots; a projection never follows one dot by another.
    pub(super) fn at_range_dots(&self) -> bool {
        self.at(&TokenKind::Dot)
            && self
                .tokens
                .get(self.cursor + 1)
                .is_some_and(|token| token.kind == TokenKind::Dot)
    }

    /// A loop body discards its value, so its final expression is optional and
    /// normalizes to the `0` agents previously wrote by hand.
    pub(super) fn loop_body(&mut self, description: &str) -> Result<Expr, Diagnostic> {
        let start = self
            .expect(&TokenKind::LBrace, &format!("`{{` before {description}"))?
            .span;
        let (statements, tail, end) = self
            .block_contents(true)
            .map_err(|diagnostic| Self::attach_block_help(diagnostic, description))?;
        let span = start.merge(end);
        let tail = tail.unwrap_or_else(|| super::statement_if::zero_at_end(span));
        Ok(Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(tail),
            },
            span,
        })
    }

    /// The operator of `x += …` when `cursor` is at it.
    pub(super) fn compound_operator(&self, cursor: usize) -> Option<Compound> {
        if let Some(op) = self.compound_bit_operator(cursor) {
            return Some(Compound::Bit(op));
        }
        let op = match self.tokens.get(cursor).map(|token| &token.kind)? {
            TokenKind::Plus => BinaryOp::Add,
            TokenKind::Minus => BinaryOp::Sub,
            TokenKind::Star => BinaryOp::Mul,
            TokenKind::Slash => BinaryOp::Div,
            TokenKind::Percent => BinaryOp::Rem,
            _ => return None,
        };
        self.tokens
            .get(cursor + 1)
            .is_some_and(|token| token.kind == TokenKind::Eq)
            .then_some(Compound::Plain(op))
    }
}
