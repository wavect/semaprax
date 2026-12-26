//! `a & b`, `a | b`, `a ^ b`, `a << n`, `a >> n` and `~a`: parse-level
//! spelling of the `i64` functions of Numeric Functions v1.
//!
//! Only `i64` has these functions, so an operator is accepted where the source
//! certainly spells that type and refused everywhere else.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, UnaryOp};
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

use super::string_plus::Text;
use super::{casts, Parser};

const REFERENCE_HELP: &str = "there is no reference operator: write the name alone; a parameter \
                              declared `name: borrow T` borrows its argument";
const LOGICAL_SHIFT_HELP: &str =
    "`>>` keeps the sign; the shift that fills with zeros is `i64_ushr(value, count)`";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BitOp {
    And,
    Or,
    Xor,
    Shl,
    Shr,
}

/// The operator of a compound assignment.
#[derive(Clone, Copy)]
pub(super) enum Compound {
    Plain(BinaryOp),
    Bit(BitOp),
}

impl BitOp {
    /// Rust's order: above comparisons and below `+`.
    pub(super) fn level(self) -> u8 {
        match self {
            Self::Or => 5,
            Self::Xor => 6,
            Self::And => 7,
            Self::Shl | Self::Shr => 8,
        }
    }

    fn shifts(self) -> bool {
        matches!(self, Self::Shl | Self::Shr)
    }

    fn text(self) -> &'static str {
        match self {
            Self::And => "&",
            Self::Or => "|",
            Self::Xor => "^",
            Self::Shl => "<<",
            Self::Shr => ">>",
        }
    }

    fn function(self) -> &'static str {
        match self {
            Self::And => "i64_bit_and",
            Self::Or => "i64_bit_or",
            Self::Xor => "i64_bit_xor",
            Self::Shl => "i64_shl",
            Self::Shr => "i64_shr",
        }
    }

    fn call(self) -> String {
        let second = if self.shifts() { "count" } else { "b" };
        format!("{}(a, {second})", self.function())
    }
}

/// How tightly the parser binds `op`. The gap above the comparisons holds the
/// bit operators, which the canonical text never prints.
pub(super) fn level(op: BinaryOp) -> u8 {
    match op.precedence() {
        low @ 0..=4 => low,
        arithmetic => arithmetic + 4,
    }
}

/// Whether two tokens touch, as the halves of `<<` and `>>` do. Inserted
/// tokens have empty spans and never form an operator.
pub(super) fn touches(tokens: &[Token], first: usize) -> bool {
    match (tokens.get(first), tokens.get(first + 1)) {
        (Some(a), Some(b)) => a.span.start < a.span.end && a.span.end == b.span.start,
        _ => false,
    }
}

impl Parser {
    fn pair_at(&self, cursor: usize, first: &TokenKind, second: &TokenKind) -> bool {
        let kind = |index: usize| self.tokens.get(index).map(|token| &token.kind);
        kind(cursor) == Some(first)
            && kind(cursor + 1) == Some(second)
            && touches(&self.tokens, cursor)
    }

    /// The bit operator at the cursor, in a position after an operand.
    pub(super) fn bit_operator(&self) -> Option<BitOp> {
        Some(match self.current().kind {
            TokenKind::Amp => BitOp::And,
            TokenKind::Pipe => BitOp::Or,
            TokenKind::Caret => BitOp::Xor,
            TokenKind::Lt if self.pair_at(self.cursor, &TokenKind::Lt, &TokenKind::Lt) => {
                BitOp::Shl
            }
            TokenKind::Gt if self.pair_at(self.cursor, &TokenKind::Gt, &TokenKind::Gt) => {
                BitOp::Shr
            }
            _ => return None,
        })
    }

    /// The bit operator of `x &= …` when `cursor` is at it. Like every other
    /// compound operator, each spelling is exactly two tokens.
    pub(super) fn compound_bit_operator(&self, cursor: usize) -> Option<BitOp> {
        if self.pair_at(cursor, &TokenKind::Lt, &TokenKind::Le) {
            return Some(BitOp::Shl);
        }
        if self.pair_at(cursor, &TokenKind::Gt, &TokenKind::Ge) {
            return Some(BitOp::Shr);
        }
        let op = match self.tokens.get(cursor)?.kind {
            TokenKind::Amp => BitOp::And,
            TokenKind::Pipe => BitOp::Or,
            TokenKind::Caret => BitOp::Xor,
            _ => return None,
        };
        (self.tokens.get(cursor + 1)?.kind == TokenKind::Eq).then_some(op)
    }

    /// Parse the right operand of the bit operator at the cursor.
    #[inline(never)]
    pub(super) fn bit_continuation(
        &mut self,
        left: Expr,
        op: BitOp,
        allow_record_literals: bool,
    ) -> Result<Expr, Diagnostic> {
        self.bump();
        if op.shifts() {
            self.bump();
            if op == BitOp::Shr && self.at(&TokenKind::Gt) && touches(&self.tokens, self.cursor - 1)
            {
                return Err(self
                    .error_here("SPX-P201", "expected an expression")
                    .with_help(LOGICAL_SHIFT_HELP));
            }
        }
        let height = std::mem::take(&mut self.levels.height);
        let right = self.expression_with_record_literals(op.level() + 1, allow_record_literals)?;
        self.levels.height = self.levels.height.max(height);
        self.raise(1)?;
        self.bit_operation(left, op, right)
    }

    /// `left op right` as the call it means.
    pub(super) fn bit_operation(
        &self,
        left: Expr,
        op: BitOp,
        right: Expr,
    ) -> Result<Expr, Diagnostic> {
        let types = [&left, &right].map(|value| self.bit_operand(value));
        let span = left.span.merge(right.span);
        for (value, ty) in [&left, &right].into_iter().zip(types) {
            if let Some(ty) = ty.filter(|ty| *ty != "i64") {
                let help = match (op, ty) {
                    (BitOp::And, "bool") => "join conditions with `&&`".to_owned(),
                    (BitOp::Or, "bool") => "join conditions with `||`".to_owned(),
                    (BitOp::Xor, "bool") => "two conditions differ when `a != b`".to_owned(),
                    _ => type_help(ty, &op.call()),
                };
                return Err(self.bit_refusal(undefined(op.text(), ty), value.span, help));
            }
        }
        // Both operands of `&`, `|` and `^` have one type, as in arithmetic. A
        // shift count says nothing about the shifted value.
        if types[0].is_none() && (op.shifts() || types[1].is_none()) {
            return Err(self.bit_refusal(undeclared(op.text()), span, undeclared_help(&op.call())));
        }
        Ok(call(op.function(), vec![left, right], span))
    }

    /// `~value` as the call it means.
    pub(super) fn complement(&self, value: Expr, span: Span) -> Result<Expr, Diagnostic> {
        const CALL: &str = "i64_bit_not(a)";
        match self.bit_operand(&value) {
            Some("i64") => Ok(call("i64_bit_not", vec![value], span)),
            Some(ty) => {
                let help = if ty == "bool" {
                    "negate a condition with `!`".to_owned()
                } else {
                    type_help(ty, CALL)
                };
                Err(self.bit_refusal(undefined("~", ty), value.span, help))
            }
            None => Err(self.bit_refusal(undeclared("~"), value.span, undeclared_help(CALL))),
        }
    }

    /// The type `value` certainly has, from what the source spells.
    fn bit_operand(&self, value: &Expr) -> Option<&'static str> {
        match &value.kind {
            ExprKind::Unary {
                op: UnaryOp::Not, ..
            } => return Some("bool"),
            ExprKind::Binary { op, .. } if op.precedence() <= 4 => return Some("bool"),
            _ => {}
        }
        if let Some(ty) = self.scalar_type(value) {
            return Some(casts::spelled(&ty));
        }
        self.certain_text(value).map(|text| match text {
            Text::Owned => "string",
            Text::View => "str",
        })
    }

    fn bit_refusal(&self, message: String, span: Span, help: String) -> Diagnostic {
        Diagnostic::error("SPX-P106", message, span)
            .at_path(&self.path)
            .with_help(help)
    }

    /// `&` where no operand precedes it: a borrow in Rust or C.
    pub(super) fn reference_refusal(&self, token: &Token) -> Option<Diagnostic> {
        (token.kind == TokenKind::Amp).then(|| {
            Diagnostic::error("SPX-P002", "unexpected `&`; did you mean `&&`?", token.span)
                .at_path(&self.path)
                .with_help(
                    self.changing_reference(token)
                        .unwrap_or(REFERENCE_HELP.to_owned()),
                )
        })
    }

    /// The form that runs for `v: &mut Vec<i64>` and `f(&mut v)` (#3068).
    fn changing_reference(&self, token: &Token) -> Option<String> {
        let tokens = &self.tokens;
        let word = |at: usize| super::assertions::word(tokens, at);
        let at = tokens
            .iter()
            .position(|known| known.kind == TokenKind::Amp && known.span == token.span)?;
        if word(at + 1) != Some("mut") {
            return None;
        }
        let reads = "a parameter declared `name: borrow T` only reads its argument";
        let parameter = (at.checked_sub(2))
            .filter(|_| tokens[at - 1].kind == TokenKind::Colon)
            .and_then(word);
        let Some(name) = parameter else {
            return Some(format!(
                "this reference has no writeback form: pass the name alone, and take the changed value from \
                 the function, `x = f(x);`; {reads}"
            ));
        };
        let mut ty = String::new();
        let mut depth = 0usize;
        for token in &tokens[at + 2..] {
            match &token.kind {
                TokenKind::Ident(word) => ty.push_str(word),
                TokenKind::Lt => {
                    depth += 1;
                    ty.push('<');
                }
                TokenKind::Gt if depth > 0 => {
                    depth -= 1;
                    ty.push('>');
                }
                TokenKind::Comma if depth > 0 => ty.push_str(", "),
                _ => break,
            }
        }
        let next = match ty.starts_with("Map<") {
            true => format!("let mut next = f({name});"),
            false => format!("{name} = f({name});"),
        };
        Some(format!(
            "this reference has no writeback form: a function that changes `{name}` takes it and gives it \
             back, `fn f({name}: {ty}) -> {ty} {{ …; {name} }}`, and the caller writes `{next}`; \
             {reads}"
        ))
    }
}

fn call(name: &str, args: Vec<Expr>, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Call {
            name: name.to_owned(),
            type_arguments: Vec::new(),
            args,
        },
        span,
    }
}

fn undefined(operator: &str, ty: &str) -> String {
    format!("`{operator}` is not defined for `{ty}`")
}

fn undeclared(operator: &str) -> String {
    format!("the type used with `{operator}` is not declared here")
}

fn undeclared_help(function: &str) -> String {
    format!("bind the value first with its type, `let a: i64 = …;`, or call `{function}`")
}

fn type_help(ty: &str, function: &str) -> String {
    match ty {
        "u8" | "usize" | "i32" => {
            format!("only `i64` has bit functions: convert with `a as i64`, then `{function}`")
        }
        _ => format!("only `i64` has bit functions, such as `{function}`"),
    }
}
