//! `if let`, integer range patterns, and `loop`: parse-level spellings of
//! `match`, a guarded binding, and `while true`.

use crate::ast::{
    BinaryOp, Expr, ExprKind, LetSyntax, MatchArm, MatchMode, MatchPattern, PatternLiteral, Span,
    Statement, Type, UnaryOp,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::for_loop::binary;
use super::Parser;

pub(super) mod copy_try;
pub(super) mod flat_try;
pub(super) mod let_else;
pub(super) mod nested_let;
pub(super) mod ok_or;
pub(super) mod while_let;

const IF_LET_VALUE_HELP: &str =
    "end every `if let` branch with a value, or add the result after it";

impl Parser {
    /// `loop {`: `loop` stays an ordinary identifier everywhere else.
    pub(super) fn at_loop(&self) -> bool {
        self.at_keyword("loop") && self.next_is(&TokenKind::LBrace)
    }

    fn next_is(&self, kind: &TokenKind) -> bool {
        self.tokens
            .get(self.cursor + 1)
            .is_some_and(|token| token.kind == *kind)
    }

    /// Bounded While-Loops v1: `while <condition> { <body> }`. The condition
    /// excludes record literals exactly like `if` conditions; the body is an
    /// ordinary block whose discarded value is checked by the verifier. The
    /// checks of its invariants at entry go to `statements`.
    pub(super) fn while_statement(
        &mut self,
        statements: &mut Vec<Statement>,
    ) -> Result<Statement, Diagnostic> {
        if self.at_loop() {
            return self.loop_statement();
        }
        let start = self.keyword("while")?.span;
        let mut condition = self.expression_with_record_literals(0, false)?;
        let clauses = self.loop_clauses()?;
        let mut body = self.loop_body("`while` body")?;
        Self::check_invariants(clauses, &mut condition, &mut body, statements);
        let span = start.merge(body.span);
        Ok(Statement::While {
            condition: Box::new(condition),
            body: Box::new(body),
            span,
        })
    }

    /// `decreases measure` as the hidden binding that starts the body.
    pub(super) fn decreases_clause(&mut self) -> Result<Statement, Diagnostic> {
        let start = self.bump().span;
        let value = self.expression_with_record_literals(0, false)?;
        Ok(Statement::Let {
            syntax: LetSyntax::Decreases,
            name: self.discard_name(),
            name_span: start,
            mutable: false,
            declared: Some(Type::I64),
            span: start.merge(value.span),
            value,
        })
    }

    pub(super) fn measure_body(body: &mut Expr, measure: Option<Statement>) {
        if let (ExprKind::Block { statements, .. }, Some(measure)) = (&mut body.kind, measure) {
            statements.insert(0, measure);
        }
    }

    /// `loop { body }` is `while true { body }`.
    pub(super) fn loop_statement(&mut self) -> Result<Statement, Diagnostic> {
        let start = self.bump().span;
        let body = self.loop_body("`loop` body")?;
        let span = start.merge(body.span);
        Ok(Statement::While {
            condition: Box::new(Expr {
                kind: ExprKind::Bool(true),
                span: start,
            }),
            body: Box::new(body),
            span,
        })
    }

    /// `a..=b` or `a..b` after the literal `first`: a fresh binding and the
    /// guard that bounds it. Any other pattern passes through.
    pub(super) fn range_pattern(
        &mut self,
        first: MatchPattern,
    ) -> Result<(MatchPattern, Option<Expr>), Diagnostic> {
        let MatchPattern::Literal { value: low, span } = &first else {
            return Ok((first, None));
        };
        if !self.at_range_dots() {
            return Ok((first, None));
        }
        let (low, low_span) = (*low, *span);
        self.bump();
        self.bump();
        let inclusive = self.take(&TokenKind::Eq);
        let last = self.match_pattern_atom()?;
        let span = low_span.merge(last.span());
        let refuse =
            |message: &str| Err(Diagnostic::error("SPX-P206", message, span).at_path(&self.path));
        let MatchPattern::Literal { value: high, .. } = &last else {
            return refuse("a range pattern ends with an integer literal");
        };
        let ordered = match (&low, high) {
            (PatternLiteral::Int(low), PatternLiteral::Int(high)) => low.cmp(high),
            (PatternLiteral::Int32(low), PatternLiteral::Int32(high)) => low.cmp(high),
            (PatternLiteral::Uint8(low), PatternLiteral::Uint8(high)) => low.cmp(high),
            (PatternLiteral::Usize(low), PatternLiteral::Usize(high)) => low.cmp(high),
            _ => return refuse("range pattern bounds are integer literals of one type"),
        };
        if ordered.is_gt() || (ordered.is_eq() && !inclusive) {
            return refuse("the range pattern matches no value");
        }
        // Expressions spell a negative value as a negation, except the minimum.
        let bound = |value: &PatternLiteral, span| {
            let (kind, negative) = match *value {
                PatternLiteral::Int(value) if value < 0 && value != i64::MIN => {
                    (ExprKind::Int(-value), true)
                }
                PatternLiteral::Int32(value) if value < 0 && value != i32::MIN => {
                    (ExprKind::Int32(-value), true)
                }
                PatternLiteral::Int(value) => (ExprKind::Int(value), false),
                PatternLiteral::Int32(value) => (ExprKind::Int32(value), false),
                PatternLiteral::Uint8(value) => (ExprKind::Uint8(value), false),
                PatternLiteral::Usize(value) => (ExprKind::Usize(value), false),
                _ => unreachable!("range bounds were checked as integers"),
            };
            let literal = Expr { kind, span };
            if !negative {
                return literal;
            }
            Expr {
                kind: ExprKind::Unary {
                    op: UnaryOp::Neg,
                    value: Box::new(literal),
                },
                span,
            }
        };
        let (low, high) = (bound(&low, low_span), bound(high, last.span()));
        let name = self.discard_name();
        let value = |span| Expr {
            kind: ExprKind::Var(name.clone()),
            span,
        };
        let upper = if inclusive {
            BinaryOp::Le
        } else {
            BinaryOp::Lt
        };
        let guard = binary(
            BinaryOp::And,
            binary(BinaryOp::Ge, value(low.span), low),
            binary(upper, value(high.span), high),
        );
        Ok((MatchPattern::Binding { name, span }, Some(guard)))
    }

    /// `if let` where a value is required. A block item takes the statement
    /// `if` route instead.
    pub(super) fn if_let_expression(&mut self, start: Span) -> Result<Expr, Diagnostic> {
        let (pattern, scrutinee) = self.if_let_header()?;
        let then_branch = self.if_let_branch("`if let` value")?;
        if !self.at_keyword("else") {
            return Err(self.if_let_needs_value(then_branch.span));
        }
        self.bump();
        let else_branch = if self.at_keyword("if") {
            let nested_start = self.bump().span;
            self.below(1, |parser| parser.if_expression(nested_start))?
        } else {
            self.if_let_branch("`else`")?
        };
        Ok(self.if_let_match(start, pattern, scrutinee, then_branch, else_branch))
    }

    fn if_let_branch(&mut self, description: &str) -> Result<Expr, Diagnostic> {
        self.block(description).map_err(|diagnostic| {
            if diagnostic.code == "SPX-P203" && diagnostic.help.is_none() {
                diagnostic.with_help(IF_LET_VALUE_HELP)
            } else {
                diagnostic
            }
        })
    }

    fn if_let_needs_value(&self, span: Span) -> Diagnostic {
        Diagnostic::error("SPX-P203", "block requires a final value expression", span)
            .at_path(&self.path)
            .with_help(IF_LET_VALUE_HELP)
    }

    /// `let pattern = scrutinee` up to the branch.
    pub(super) fn if_let_header(&mut self) -> Result<(MatchPattern, Expr), Diagnostic> {
        self.keyword("let")?;
        let pattern = self.match_pattern()?;
        self.expect(&TokenKind::Eq, "`=` after `if let` pattern")?;
        let scrutinee = self.expression_with_record_literals(0, false)?;
        if self.popped_test(&pattern, &scrutinee).is_some() {
            self.release_taken(&scrutinee);
        }
        self.declare_payload(&pattern, &scrutinee);
        let texts = self.node_texts(&pattern);
        self.declare_parameters(texts.iter().map(|name| (name.as_str(), &Type::Str)));
        if let Some((name, ty)) = self.noted_payload(&pattern, &scrutinee) {
            self.declare_parameters(std::iter::once((name.as_str(), &ty)));
        }
        Ok((pattern, scrutinee))
    }

    /// Record the scalar payload that `Some(name)` binds in the block at the
    /// cursor, when the source spells the scrutinee as `Option<scalar>`.
    fn declare_payload(&mut self, pattern: &MatchPattern, scrutinee: &Expr) {
        let MatchPattern::Variant {
            type_name,
            case_name,
            fields,
            ..
        } = pattern
        else {
            return;
        };
        let [field] = fields.as_slice() else {
            return;
        };
        if type_name != "Option" || case_name != "Some" {
            return;
        }
        if let Some((_, element)) = super::method_calls::taken::taken(scrutinee) {
            let element = element.clone();
            self.declare_parameters(std::iter::once((field.binding.as_str(), &element)));
            return;
        }
        let payload = match &scrutinee.kind {
            ExprKind::Var(name) => match self.strings.declared(name, self.cursor) {
                Some(Type::Named { name, arguments }) if name == "Option" => {
                    arguments.first().cloned()
                }
                _ => None,
            },
            ExprKind::Call { name, .. } => self
                .option_result(name)
                .or_else(|| self.read_number(scrutinee)),
            _ => None,
        };
        if let Some(payload) = payload.filter(super::casts::is_scalar) {
            self.declare_parameters(std::iter::once((field.binding.as_str(), &payload)));
        }
    }

    /// The number that `string_to_i64(text)` reads, while a `let v = [];` waits
    /// for the type that a push of it shows (`open_lists`).
    pub(super) fn read_number(&self, scrutinee: &Expr) -> Option<Type> {
        let ExprKind::Call { name, .. } = &scrutinee.kind else {
            return None;
        };
        let ty = match name.as_str() {
            "string_to_i64" => Type::I64,
            "string_to_f64" => Type::F64,
            _ => return None,
        };
        (self.awaits_element() && !self.introduces(name)).then_some(ty)
    }

    /// The payload of a function of this file declared `-> Option<scalar>`.
    pub(super) fn option_result(&self, name: &str) -> Option<Type> {
        let at = self.strings.returns(&self.tokens, name, "Option")?;
        let kind = |index: usize| self.tokens.get(index).map(|token| &token.kind);
        match (kind(at + 1), kind(at + 2), kind(at + 3)) {
            (Some(TokenKind::Lt), Some(TokenKind::Ident(word)), Some(TokenKind::Gt)) => {
                super::casts::scalar_word(word)
            }
            _ => None,
        }
    }

    /// `match scrutinee { pattern => then, _ => otherwise, }`, or `match own`
    /// where the scrutinee is an owned value (`owned_match.rs`).
    pub(super) fn if_let_match(
        &mut self,
        start: Span,
        pattern: MatchPattern,
        scrutinee: Expr,
        then_branch: Expr,
        otherwise: Expr,
    ) -> Expr {
        let end = otherwise.span;
        let arm = |pattern: MatchPattern, value: Expr| MatchArm {
            span: pattern.span().merge(value.span),
            pattern,
            guard: None,
            value,
        };
        let mut arms = vec![
            arm(self.bare_none(pattern), then_branch),
            arm(MatchPattern::Wildcard { span: end }, otherwise),
        ];
        if let Some(value) = self.popped_match(&scrutinee, &mut arms, start.merge(end)) {
            return value;
        }
        let mode = self.settle_match_mode(MatchMode::Value, &scrutinee, &mut arms);
        Expr {
            span: start.merge(end),
            kind: ExprKind::Match {
                mode,
                scrutinee: Box::new(scrutinee),
                arms,
            },
        }
    }
}
