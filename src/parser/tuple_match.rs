//! `match (a, b) { (Some(x), 1) => …, (None, _) => …, _ => … }` and a pattern
//! inside a pattern, `Err(Bank::NoFunds { need }) => …`: the parse-level spelling
//! of a chain of `if` over the values.
//!
//! ```text
//! match (half(n), kind) { (Some(x), 1) => x, (None, _) => 7, _ => 8, }
//!
//! let _if1 = half(n);
//! let _if2 = match _if1 { Some(_) => true, None => false, };
//! let _if4: i64 = match _if1 { Some(_if3) => _if3, None => 0, };
//! if _if2 && kind == 1 { let x: i64 = _if4; x } else { if !_if2 { 7 } else { 8 } }
//! ```
//!
//! The values are read once, from left to right; a name is read where it stands.
//! The rows are tried in order and each body stands once, however the rows
//! overlap. The last row that can be reached needs no test: this file proves
//! that the rows cover every combination, and reports one that is missing. What
//! a case holds is read before the rows, so its type is one that the source shows
//! and that has a value for the other cases (`lowering`). A pattern inside a
//! pattern is a pattern for the value that the case holds (`patterns`).

use crate::ast::{
    Expr, ExprKind, MatchArm, MatchMode, MatchPattern, PatternLiteral, Span, Statement, Type,
    UnaryOp,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::casts::is_scalar;
use super::method_calls::taken::{choose, holds, taken};
use super::Parser;

pub(super) mod by_case;
mod lowering;
pub(super) mod patterns;

/// Each row nests the rest of the chain.
const MAX_ROWS: usize = 64;
const ROW_HELP: &str = "write one pattern for each value, `(Some(x), 1) => …`, and `_ => …` for \
                        the rest; a pattern is a literal, a name, `_`, or a case with patterns in it";

/// What a pattern asks of one value.
#[derive(Clone)]
enum Test {
    /// `_`, or a name that takes any value.
    Any,
    Literals(Vec<Expr>),
    /// The cases of one type.
    Cases(Vec<Case>),
    /// The fields of a record or a tuple that are not `_`.
    Fields(Vec<(String, Test)>),
}

#[derive(Clone)]
struct Case {
    name: String,
    /// The fields that are not `_`.
    fields: Vec<(String, Test)>,
}

/// A name in a row, with the value it takes: the column, then the parts.
#[derive(Clone)]
struct Binding {
    path: Vec<usize>,
    name: String,
    span: Span,
}

/// One row: several when it is written `(a, b) | (c, d)`.
struct Row {
    choices: Vec<Vec<Test>>,
    bindings: Vec<Binding>,
    range: Option<Expr>,
    span: Span,
}

struct Arm {
    row: Row,
    guard: Option<Expr>,
    value: Expr,
}

/// One value that the rows look at.
struct Column {
    /// The name or the field that every row reads.
    value: Expr,
    ty: Option<Type>,
    /// Whether this rewrite named the value.
    named: bool,
    /// Whether a row gives the whole value a name.
    kept: bool,
    /// Whether the value is in `v.pop()`, which has no `Option` to name.
    popped: Option<Expr>,
    /// The type with the cases below.
    owner: String,
    cases: Vec<String>,
    tested: Vec<String>,
    /// The test of each case.
    flags: Vec<(String, Expr)>,
    parts: Vec<Part>,
}

/// A value inside a value: the case, empty for a record, and the field.
struct Part {
    case: String,
    field: String,
    span: Span,
    column: Column,
}

impl Column {
    fn new(value: Expr, ty: Option<Type>, named: bool) -> Self {
        Self {
            value,
            ty,
            named,
            kept: false,
            popped: None,
            owner: String::new(),
            cases: Vec::new(),
            tested: Vec::new(),
            flags: Vec::new(),
            parts: Vec::new(),
        }
    }

    fn part(&self, case: &str, field: &str) -> Option<&Column> {
        self.parts
            .iter()
            .find(|part| part.case == case && part.field == field)
            .map(|part| &part.column)
    }
}

fn at(kind: ExprKind, span: Span) -> Expr {
    Expr { kind, span }
}

fn block(statements: Vec<Statement>, tail: Expr) -> Expr {
    let span = tail.span;
    at(
        ExprKind::Block {
            statements,
            tail: Box::new(tail),
        },
        span,
    )
}

fn as_block(value: Expr) -> Expr {
    match value.kind {
        ExprKind::Block { .. } => value,
        _ => block(Vec::new(), value),
    }
}

fn not(value: Expr) -> Expr {
    let span = value.span;
    at(
        ExprKind::Unary {
            op: UnaryOp::Not,
            value: Box::new(value),
        },
        span,
    )
}

fn literal(value: PatternLiteral, span: Span) -> Expr {
    let negated = |kind| {
        at(
            ExprKind::Unary {
                op: UnaryOp::Neg,
                value: Box::new(at(kind, span)),
            },
            span,
        )
    };
    match value {
        PatternLiteral::Int(value) if value < 0 && value != i64::MIN => {
            negated(ExprKind::Int(-value))
        }
        PatternLiteral::Int32(value) if value < 0 && value != i32::MIN => {
            negated(ExprKind::Int32(-value))
        }
        PatternLiteral::Int(value) => at(ExprKind::Int(value), span),
        PatternLiteral::Int32(value) => at(ExprKind::Int32(value), span),
        PatternLiteral::Uint8(value) => at(ExprKind::Uint8(value), span),
        PatternLiteral::Usize(value) => at(ExprKind::Usize(value), span),
        PatternLiteral::Char(value) => at(ExprKind::Char(value), span),
        PatternLiteral::Bool(value) => at(ExprKind::Bool(value), span),
    }
}

/// The word of a literal, for comparison and messages.
fn spelled(value: &Expr) -> String {
    match &value.kind {
        ExprKind::Int(value) => value.to_string(),
        ExprKind::Int32(value) => format!("{value}i32"),
        ExprKind::Uint8(value) => format!("{value}u8"),
        ExprKind::Usize(value) => format!("{value}usize"),
        ExprKind::Char(value) => {
            char::from_u32(*value).map_or_else(|| value.to_string(), |c| format!("{c:?}"))
        }
        ExprKind::Bool(value) => value.to_string(),
        ExprKind::String(text) => format!("{text:?}"),
        ExprKind::Unary { value, .. } => format!("-{}", spelled(value)),
        _ => String::new(),
    }
}

/// The case that holds a value and the one beside it.
fn prelude_cases(owner: &str) -> Option<[&'static str; 2]> {
    match owner {
        "Option" => Some(["Some", "None"]),
        "Result" => Some(["Ok", "Err"]),
        _ => None,
    }
}

fn two_arms(
    mode: MatchMode,
    scrutinee: &Expr,
    first: (MatchPattern, Expr),
    second: (MatchPattern, Expr),
) -> Expr {
    let span = scrutinee.span;
    let arm = |(pattern, value): (MatchPattern, Expr)| MatchArm {
        pattern,
        guard: None,
        value,
        span,
    };
    at(
        ExprKind::Match {
            mode,
            scrutinee: Box::new(scrutinee.clone()),
            arms: vec![arm(first), arm(second)],
        },
        span,
    )
}

/// How often [`Coverage::missing`] may divide the rows.
const MAX_STEPS: usize = 20_000;

/// The search for a combination that no row takes.
struct Coverage<'a> {
    any: &'a Test,
    steps: usize,
}

impl<'a> Coverage<'a> {
    /// One word for each column that `rows` leave open.
    fn missing(&mut self, rows: &[Vec<&'a Test>], columns: &[&'a Column]) -> Option<Vec<String>> {
        if rows.is_empty() {
            return Some(vec!["_".to_owned(); columns.len()]);
        }
        let (column, others) = columns.split_first()?;
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return Some(vec!["_".to_owned(); columns.len()]);
        }
        if rows.iter().all(|row| matches!(row[0], Test::Any)) {
            let rest: Vec<Vec<&Test>> = rows.iter().map(|row| row[1..].to_vec()).collect();
            let mut words = self.missing(&rest, others)?;
            words.insert(0, "_".to_owned());
            return Some(words);
        }
        if rows.iter().any(|row| matches!(row[0], Test::Cases(_))) {
            for case in &column.cases {
                let parts: Vec<&Part> = (column.parts.iter())
                    .filter(|part| part.case == *case)
                    .collect();
                let mut open = Vec::new();
                for row in rows {
                    match row[0] {
                        Test::Any => open.push(self.divided(&parts, &[], &row[1..])),
                        Test::Cases(given) => {
                            for given in given.iter().filter(|given| given.name == *case) {
                                open.push(self.divided(&parts, &given.fields, &row[1..]));
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(words) = self.missing_parts(&open, &parts, others) {
                    let (inner, rest) = words.split_at(parts.len());
                    return Some(joined(column.case_word(case, &parts, inner), rest));
                }
            }
            return None;
        }
        if rows.iter().any(|row| matches!(row[0], Test::Fields(_))) {
            let parts: Vec<&Part> = column.parts.iter().collect();
            let open: Vec<Vec<&Test>> = rows
                .iter()
                .map(|row| match row[0] {
                    Test::Fields(given) => self.divided(&parts, given, &row[1..]),
                    _ => self.divided(&parts, &[], &row[1..]),
                })
                .collect();
            let words = self.missing_parts(&open, &parts, others)?;
            let (inner, rest) = words.split_at(parts.len());
            let fields: Vec<String> = (parts.iter().zip(inner))
                .map(|(part, word)| format!("{}: {word}", part.field))
                .collect();
            return Some(joined(format!("{{ {} }}", fields.join(", ")), rest));
        }
        // Literals, then every value that no row names.
        let mut words: Vec<Option<String>> = Vec::new();
        for row in rows {
            if let Test::Literals(values) = row[0] {
                for value in values {
                    let word = Some(spelled(value));
                    if !words.contains(&word) {
                        words.push(word);
                    }
                }
            }
        }
        let truth = |word: &Option<String>| matches!(word.as_deref(), Some("true" | "false"));
        if words.iter().any(truth) {
            words = ["true", "false"].map(|word| Some(word.to_owned())).to_vec();
        } else {
            words.push(None);
        }
        for word in words {
            let open: Vec<Vec<&Test>> = rows
                .iter()
                .filter(|row| match row[0] {
                    Test::Literals(values) => {
                        (values.iter()).any(|value| Some(spelled(value)) == word)
                    }
                    _ => true,
                })
                .map(|row| row[1..].to_vec())
                .collect();
            if let Some(rest) = self.missing(&open, others) {
                return Some(joined(word.unwrap_or_else(|| "_".to_owned()), &rest));
            }
        }
        None
    }

    /// A row with the parts of its first value in front of the other values.
    fn divided(
        &self,
        parts: &[&Part],
        given: &'a [(String, Test)],
        rest: &[&'a Test],
    ) -> Vec<&'a Test> {
        parts
            .iter()
            .map(|part| {
                (given.iter())
                    .find(|(field, _)| *field == part.field)
                    .map_or(self.any, |(_, test)| test)
            })
            .chain(rest.iter().copied())
            .collect()
    }

    fn missing_parts(
        &mut self,
        rows: &[Vec<&'a Test>],
        parts: &[&'a Part],
        others: &[&'a Column],
    ) -> Option<Vec<String>> {
        let columns: Vec<&Column> = (parts.iter())
            .map(|part| &part.column)
            .chain(others.iter().copied())
            .collect();
        self.missing(rows, &columns)
    }
}

fn joined(first: String, rest: &[String]) -> Vec<String> {
    let mut words = vec![first];
    words.extend_from_slice(rest);
    words
}

impl Column {
    /// A case with the words of its parts, as a pattern of a row spells it.
    fn case_word(&self, case: &str, parts: &[&Part], inner: &[String]) -> String {
        if prelude_cases(&self.owner).is_some() {
            return match (case, inner) {
                ("None", _) => case.to_owned(),
                (_, [word]) => format!("{case}({word})"),
                _ => format!("{case}(_)"),
            };
        }
        let fields: Vec<String> = (parts.iter().zip(inner))
            .map(|(part, word)| format!("{}: {word}", part.field))
            .collect();
        if fields.is_empty() {
            return format!("{}::{case}", self.owner);
        }
        format!("{}::{case} {{ {} }}", self.owner, fields.join(", "))
    }
}

impl Parser {
    /// Whether a `match` whose keyword is behind the cursor is over a tuple and
    /// has a row of patterns first.
    pub(super) fn at_tuple_match(&self) -> bool {
        let kind = |index: usize| self.tokens.get(index).map(|token| &token.kind);
        self.in_function_body
            && kind(self.cursor) == Some(&TokenKind::LParen)
            && self.closing_bracket(self.cursor).is_some_and(|close| {
                kind(close + 1) == Some(&TokenKind::LBrace)
                    && kind(close + 2) == Some(&TokenKind::LParen)
                    && (self.cursor + 1..close).any(|index| kind(index) == Some(&TokenKind::Comma))
            })
    }

    fn row_error(&self, message: impl Into<String>, span: Span) -> Diagnostic {
        Diagnostic::error("SPX-P206", message.into(), span)
            .at_path(&self.path)
            .with_help(ROW_HELP)
    }

    /// `match (a, b) { … }` from its `(`.
    pub(super) fn tuple_match(
        &mut self,
        start: Span,
        arm_value: impl FnMut(&mut Self) -> Result<Expr, Diagnostic>,
    ) -> Result<Expr, Diagnostic> {
        self.bump();
        let mut values = Vec::new();
        while !self.at(&TokenKind::RParen) {
            values.push(self.expression(0)?);
            if !self.take(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "`)` after the values of the `match`")?;
        self.expect(&TokenKind::LBrace, "`{` before match arms")?;
        self.rows_after_open(start, values, None, arm_value)
    }

    /// The arms after `{` of a `match` over one value, where a pattern stands
    /// inside a pattern.
    pub(super) fn nested_match(
        &mut self,
        start: Span,
        mode: MatchMode,
        scrutinee: Expr,
        arm_value: impl FnMut(&mut Self) -> Result<Expr, Diagnostic>,
    ) -> Result<Expr, Diagnostic> {
        self.rows_after_open(start, vec![scrutinee], Some(mode), arm_value)
    }

    fn rows_after_open(
        &mut self,
        start: Span,
        values: Vec<Expr>,
        single: Option<MatchMode>,
        mut arm_value: impl FnMut(&mut Self) -> Result<Expr, Diagnostic>,
    ) -> Result<Expr, Diagnostic> {
        let tuple = single.is_none();
        let mut statements = Vec::new();
        let mut columns = self.columns(values, &mut statements)?;
        let mut arms: Vec<Arm> = Vec::new();
        while !self.at(&TokenKind::RBrace) {
            if self.at(&TokenKind::Eof) {
                return Err(self.error_here("SPX-P205", "expected `}` after match arms"));
            }
            if arms.len() == MAX_ROWS {
                return Err(self
                    .error_here(
                        "SPX-P207",
                        format!("a `match` over a tuple or with nested patterns has at most {MAX_ROWS} rows"),
                    )
                    .with_help("split the `match` into named helper functions"));
            }
            let row = self.row(&mut columns, tuple)?;
            let guard = if self.at_keyword("if") {
                self.bump();
                Some(self.expression(0)?)
            } else {
                None
            };
            self.expect(&TokenKind::FatArrow, "`=>` after match pattern")?;
            let value = arm_value(self).map_err(Self::match_arm_help)?;
            self.arm_comma(Some(&value))?;
            arms.push(Arm { row, guard, value });
        }
        let end = self
            .expect(&TokenKind::RBrace, "`}` after match arms")?
            .span;
        let span = start.merge(end);
        self.cover(&columns, &arms, tuple, span)?;
        self.raise(2 * arms.len())?;
        let mode = single.unwrap_or(MatchMode::Value);
        self.rows_in_order(columns, arms, mode, span, statements)
    }

    /// The values under names, evaluated from left to right.
    fn columns(
        &mut self,
        values: Vec<Expr>,
        statements: &mut Vec<Statement>,
    ) -> Result<Vec<Column>, Diagnostic> {
        // A name is read later, so nothing beside it may change it.
        let changes = |value: &Expr| {
            let mut found = false;
            value.visit_all_nodes(&mut |node| {
                if let ExprKind::Block { statements, .. } = &node.kind {
                    found |= !statements.is_empty();
                }
            });
            found
        };
        let changed = values.iter().any(changes);
        let mut columns = Vec::with_capacity(values.len());
        for value in values {
            if taken(&value).is_some() {
                columns.push(self.popped_column(value, statements)?);
                continue;
            }
            let ty = self.tested_type(&value);
            let keeps = matches!(value.kind, ExprKind::Var(_))
                && !(changed && ty.as_ref().is_some_and(is_scalar));
            let value = if keeps {
                value
            } else {
                let value = self.bind(value, statements);
                if let ExprKind::Var(name) = &value.kind {
                    self.declare_type(name, ty.clone());
                }
                value
            };
            columns.push(Column::new(value, ty, !keeps));
        }
        Ok(columns)
    }

    /// `v.pop()`: whether the vector holds an element, and the element.
    fn popped_column(
        &mut self,
        value: Expr,
        statements: &mut Vec<Statement>,
    ) -> Result<Column, Diagnostic> {
        let (list, element) = taken(&value).expect("the caller asked");
        let (test, element, span) = (
            holds(list, element, value.span),
            element.clone(),
            value.span,
        );
        let Some(other) = self.spare(&element, &value, 0) else {
            return Err(self.unknown_part(span));
        };
        let some = self.bind(test, statements);
        let read = choose(some.clone(), as_block(value), as_block(other), span);
        let held = self.bind_typed(read, &element, statements);
        let option = Type::Named {
            name: "Option".to_owned(),
            arguments: vec![element],
        };
        let mut column = Column::new(some, Some(option), true);
        column.popped = Some(held);
        Ok(column)
    }

    /// The type of a value of the `match`, where the source shows it.
    fn tested_type(&mut self, value: &Expr) -> Option<Type> {
        if self.is_str_text(value) {
            return Some(Type::Str);
        }
        if self.is_string_text(value) {
            return Some(Type::String);
        }
        if let Some(ty) = self.scalar_type(value) {
            return Some(ty);
        }
        if let ExprKind::Var(name) = &value.kind {
            return self.strings.declared(name, self.cursor).cloned();
        }
        if let Some(ty) = self.outcome_result(value) {
            return Some(ty);
        }
        if let Some(ty) = super::method_calls::ok_or::built(value) {
            return Some(ty.clone());
        }
        if let Some(ty) = self.option_payload(value) {
            return Some(Type::Named {
                name: "Option".to_owned(),
                arguments: vec![ty],
            });
        }
        self.shown_value(value)
    }

    /// Whether the source shows that `value` is a case that may hold a text.
    pub(super) fn owned_text_value(&mut self, value: &Expr) -> bool {
        if taken(value).is_some() {
            return false;
        }
        match self.tested_type(value) {
            Some(Type::Named { name, arguments }) => {
                (prelude_cases(&name).is_some() || !self.variant_cases(&name).is_empty())
                    && self.owns_text(&Type::Named { name, arguments }, 0)
            }
            _ => false,
        }
    }

    /// Prove that the rows take every combination and that each can be reached.
    fn cover(
        &self,
        columns: &[Column],
        arms: &[Arm],
        tuple: bool,
        span: Span,
    ) -> Result<(), Diagnostic> {
        let any = Test::Any;
        let heads: Vec<&Column> = columns.iter().collect();
        let mut taken: Vec<Vec<&Test>> = Vec::new();
        let mut open = Some(Vec::new());
        for arm in arms {
            if open.is_none() {
                return Err(self.row_error(
                    "the rows before this one take every value, so it is never reached",
                    arm.row.span,
                ));
            }
            if arm.guard.is_some() || arm.row.range.is_some() {
                continue;
            }
            taken.extend(arm.row.choices.iter().map(|tests| tests.iter().collect()));
            let mut coverage = Coverage {
                any: &any,
                steps: 0,
            };
            open = coverage.missing(&taken, &heads);
        }
        let Some(words) = open else {
            return Ok(());
        };
        let words = if words.is_empty() {
            vec!["_".to_owned(); columns.len()]
        } else {
            words
        };
        let row = if tuple {
            format!("({})", words.join(", "))
        } else {
            words.join(", ")
        };
        Err(Diagnostic::error(
            "SPX-P206",
            format!("the `match` has no row for `{row}`"),
            span,
        )
        .at_path(&self.path)
        .with_help(format!(
            "add `{row} => …`, or `_ => …` for everything that is left; a row with `if` \
                     or a range does not count"
        )))
    }

    fn unknown_part(&self, span: Span) -> Diagnostic {
        self.row_error(
            "a pattern takes a value whose type the source does not show here as a scalar, a \
             `string` or a variant or record of scalars",
            span,
        )
        .with_help(
            "give the `Option` or the `Result` a name with its type first, as in `let a: \
             Option<i64> = …;`, and `match a`; for any other type name the value, `Some(x) => …`, \
             and `match x` in the arm",
        )
    }
}
