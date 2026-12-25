//! `match (a, b) { (Some(x), 1) => …, (None, _) => …, _ => … }`: the parse-level
//! spelling of a chain of `if` over the values.
//!
//! ```text
//! match (half(n), kind) { (Some(x), 1) => x, (None, _) => 7, _ => 8, }
//!
//! let _if1 = half(n);
//! let _if2 = match _if1 { Some(_) => true, None => false, };
//! let _if3: i64 = match _if1 { Some(_if4) => _if4, None => 0, };
//! if _if2 && kind == 1 { let x: i64 = _if3; x } else { if !_if2 { 7 } else { 8 } }
//! ```
//!
//! The values are read once, from left to right; a name is read where it stands.
//! The rows are tried in order and each body stands once, however the rows
//! overlap. The last row that can be reached needs no test: this file proves
//! that the rows cover every combination, and reports one that is missing. A
//! value that an `Option` or a `Result` holds is a scalar or a `string` whose
//! type the source shows, so that the other rows have something in its place.

use crate::ast::expression_statement::is_generated_name;
use crate::ast::{
    BinaryOp, Expr, ExprKind, LetSyntax, MatchArm, MatchMode, MatchPattern, MatchPatternField,
    PatternLiteral, Span, Statement, Type, UnaryOp,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::casts::is_scalar;
use super::for_loop::binary;
use super::Parser;

/// Each row nests the rest of the chain.
const MAX_ROWS: usize = 64;
const ROW_HELP: &str = "write one pattern for each value, `(Some(x), 1) => …`, and `_ => …` for \
                        the rest; a pattern is a literal, a name, `_`, or a case with a name in it";

/// What one row asks of one value.
enum Test {
    /// `_`, or a name that takes any value.
    Any,
    Literals(Vec<Expr>),
    /// The cases of one type, by their names.
    Cases(String, Vec<String>),
}

/// The value that a name of a row takes.
enum Source {
    Whole,
    Payload(&'static str),
}

struct Binding {
    column: usize,
    name: String,
    span: Span,
    source: Source,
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

/// One value of the tuple.
struct Column {
    /// The name or the field that every row reads.
    value: Expr,
    ty: Option<Type>,
    /// Whether this rewrite named the value.
    named: bool,
    /// The cases of its type and the test of each.
    flags: Vec<(String, Expr)>,
    cases: Vec<String>,
    /// The first pattern of each case of a variant of the file.
    patterns: Vec<(String, MatchPattern)>,
    payloads: Vec<(&'static str, Type, Expr)>,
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

/// The value in place of a payload that is not there.
fn spare(ty: &Type, span: Span) -> Option<Expr> {
    match ty {
        Type::String => Some(at(ExprKind::String(String::new()), span)),
        Type::F32 => Some(at(ExprKind::Float32(0), span)),
        _ => super::owned_arms::unused(ty, span),
    }
}

fn case_pattern(owner: &str, case_name: &str, binding: Option<&str>, span: Span) -> MatchPattern {
    let field = match case_name {
        "Some" | "Ok" => Some("value"),
        "Err" => Some("error"),
        _ => None,
    };
    MatchPattern::Variant {
        type_name: owner.to_owned(),
        type_span: span,
        case_name: case_name.to_owned(),
        case_span: span,
        fields: field
            .filter(|_| prelude_cases(owner).is_some())
            .map(|field| MatchPatternField {
                name: field.to_owned(),
                name_span: span,
                binding: binding.unwrap_or("_").to_owned(),
                binding_span: span,
                span,
            })
            .into_iter()
            .collect(),
        span,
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

/// A combination that no row takes, one word for each value.
fn missing(rows: &[Vec<&Test>], columns: &[Column], column: usize) -> Option<Vec<String>> {
    if rows.is_empty() {
        return Some(vec!["_".to_owned(); columns.len() - column]);
    }
    if column == columns.len() {
        return None;
    }
    let mut words: Vec<String> = Vec::new();
    for test in rows.iter().map(|row| row[column]) {
        let named: Vec<String> = match test {
            Test::Any => continue,
            Test::Literals(values) => values.iter().map(spelled).collect(),
            Test::Cases(_, names) => names.clone(),
        };
        for word in named {
            if !words.contains(&word) {
                words.push(word);
            }
        }
    }
    let cases = &columns[column].cases;
    let truth = words.iter().any(|word| word == "true" || word == "false");
    // `None`: every value that no row names.
    let mut values: Vec<Option<String>> = Vec::new();
    if !cases.is_empty() {
        values.extend(cases.iter().cloned().map(Some));
    } else if truth {
        values.extend(["true", "false"].map(|word| Some(word.to_owned())));
    } else {
        values.extend(words.into_iter().map(Some));
        values.push(None);
    }
    for value in values {
        let taken: Vec<Vec<&Test>> = rows
            .iter()
            .filter(|row| match (row[column], &value) {
                (Test::Any, _) => true,
                (_, None) => false,
                (Test::Literals(values), Some(word)) => {
                    values.iter().any(|value| spelled(value) == *word)
                }
                (Test::Cases(_, names), Some(word)) => names.contains(word),
            })
            .cloned()
            .collect();
        if let Some(mut rest) = missing(&taken, columns, column + 1) {
            let word = value.map_or_else(
                || "_".to_owned(),
                |word| match word.as_str() {
                    "Some" | "Ok" | "Err" if !cases.is_empty() => format!("{word}(_)"),
                    _ => word,
                },
            );
            rest.insert(0, word);
            return Some(rest);
        }
    }
    None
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
        mut arm_value: impl FnMut(&mut Self) -> Result<Expr, Diagnostic>,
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
        let mut statements = Vec::new();
        let mut columns = self.columns(values, &mut statements);
        let mut arms: Vec<Arm> = Vec::new();
        while !self.at(&TokenKind::RBrace) {
            if self.at(&TokenKind::Eof) {
                return Err(self.error_here("SPX-P205", "expected `}` after match arms"));
            }
            if arms.len() == MAX_ROWS {
                return Err(self
                    .error_here(
                        "SPX-P207",
                        format!("a `match` over a tuple has at most {MAX_ROWS} rows"),
                    )
                    .with_help("split the `match` into named helper functions"));
            }
            let row = self.row(&mut columns)?;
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
        self.cover(&columns, &arms, span)?;
        self.raise(2 * arms.len())?;
        self.read_cases(&mut columns, &arms, &mut statements)?;
        let chain = rows(&columns, arms, span);
        Ok(if statements.is_empty() {
            chain
        } else {
            Expr {
                span,
                ..block(statements, chain)
            }
        })
    }

    /// The values under names, evaluated from left to right.
    fn columns(&mut self, values: Vec<Expr>, statements: &mut Vec<Statement>) -> Vec<Column> {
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
        values
            .into_iter()
            .map(|value| {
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
                Column {
                    named: !keeps,
                    value,
                    ty,
                    flags: Vec::new(),
                    cases: Vec::new(),
                    patterns: Vec::new(),
                    payloads: Vec::new(),
                }
            })
            .collect()
    }

    /// The type of a value of the tuple, where the source shows it.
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
        // A pop here is the element, not an `Option`.
        let popped = super::method_calls::taken::taken(value).is_some();
        let held = if popped {
            None
        } else {
            self.option_payload(value)
        };
        held.map(|ty| Type::Named {
            name: "Option".to_owned(),
            arguments: vec![ty],
        })
    }

    /// `(p, q)`, several of them with `|`, or `_`.
    fn row(&mut self, columns: &mut [Column]) -> Result<Row, Diagnostic> {
        let start = self.current().span;
        let mut row = Row {
            choices: Vec::new(),
            bindings: Vec::new(),
            range: None,
            span: start,
        };
        if matches!(&self.current().kind, TokenKind::Ident(word) if word == "_") {
            self.bump();
            row.choices
                .push(columns.iter().map(|_| Test::Any).collect());
            return Ok(row);
        }
        loop {
            if !self.at(&TokenKind::LParen) {
                let span = self.current().span;
                return Err(
                    self.row_error("a `match` over a tuple has rows `(…, …)` and `_`", span)
                );
            }
            self.bump();
            let mut tests = Vec::new();
            while !self.at(&TokenKind::RParen) {
                let Some(column) = columns.get_mut(tests.len()) else {
                    break;
                };
                let test = self.column_test(tests.len(), column, &mut row)?;
                tests.push(test);
                if !self.take(&TokenKind::Comma) {
                    break;
                }
            }
            if tests.len() != columns.len() || !self.at(&TokenKind::RParen) {
                let span = start.merge(self.current().span);
                return Err(self.row_error(
                    format!(
                        "the `match` is over {} values, and this row has another number of patterns",
                        columns.len()
                    ),
                    span,
                ));
            }
            let end = self.bump().span;
            row.span = start.merge(end);
            row.choices.push(tests);
            if !self.take(&TokenKind::Pipe) {
                break;
            }
        }
        let named = row.bindings.iter().any(|binding| binding.name != "_");
        if row.choices.len() > 1 && (named || row.range.is_some()) {
            return Err(self.row_error(
                "rows joined with `|` cannot name a value: write a row for each",
                row.span,
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for binding in &row.bindings {
            if binding.name != "_" && !seen.insert(binding.name.clone()) {
                return Err(self.row_error(
                    format!("the row names `{}` twice", binding.name),
                    binding.span,
                ));
            }
        }
        for binding in &row.bindings {
            let ty = columns[binding.column].bound_type(&binding.source);
            self.declare_type(&binding.name, ty);
        }
        Ok(row)
    }

    fn column_test(
        &mut self,
        index: usize,
        column: &mut Column,
        row: &mut Row,
    ) -> Result<Test, Diagnostic> {
        if matches!(self.current().kind, TokenKind::String(_)) {
            let mut texts = Vec::new();
            loop {
                let token = self.bump().clone();
                let TokenKind::String(text) = token.kind else {
                    return Err(self.row_error("a text stands beside texts only", token.span));
                };
                texts.push(at(ExprKind::String(text), token.span));
                if !self.take(&TokenKind::Pipe) {
                    return Ok(Test::Literals(texts));
                }
            }
        }
        let pattern = self.match_pattern()?;
        let (pattern, range) = self.range_pattern(pattern)?;
        let pattern = self.bare_none(pattern);
        if let Some(range) = range {
            row.range = Some(match row.range.take() {
                Some(first) => binary(BinaryOp::And, first, range),
                None => range,
            });
        }
        let alternatives = match pattern {
            MatchPattern::Or { alternatives, .. } => alternatives,
            pattern => vec![pattern],
        };
        let alone = alternatives.len() == 1;
        let mut literals = Vec::new();
        let mut cases: Option<(String, Vec<String>)> = None;
        for pattern in alternatives {
            let pattern = self.bare_none(pattern);
            let kept = pattern.clone();
            match pattern {
                MatchPattern::Wildcard { .. } if alone => return Ok(Test::Any),
                MatchPattern::Binding { name, span } if alone => {
                    row.bindings.push(Binding {
                        column: index,
                        name,
                        span,
                        source: Source::Whole,
                    });
                    return Ok(Test::Any);
                }
                MatchPattern::Literal { value, span } => literals.push(literal(value, span)),
                MatchPattern::Variant {
                    type_name,
                    case_name,
                    fields,
                    span,
                    ..
                } => {
                    for field in fields.iter().filter(|field| field.binding != "_") {
                        let source = prelude_cases(&type_name)
                            .and_then(|known| known.into_iter().find(|name| *name == case_name));
                        let (Some(source), true) = (source, alone) else {
                            return Err(self.row_error(
                                format!("a row of this `match` cannot name the value in `{type_name}::{case_name}`: `match` that value alone in the arm"),
                                span,
                            ));
                        };
                        row.bindings.push(Binding {
                            column: index,
                            name: field.binding.clone(),
                            span: field.binding_span,
                            source: Source::Payload(source),
                        });
                    }
                    let (owner, names) =
                        cases.get_or_insert_with(|| (type_name.clone(), Vec::new()));
                    if *owner != type_name {
                        return Err(self.row_error("the cases are of two types", span));
                    }
                    column.patterns.push((case_name.clone(), kept));
                    names.push(case_name);
                }
                other => {
                    return Err(self.row_error(
                        "a row of a `match` over a tuple takes no such pattern",
                        other.span(),
                    ));
                }
            }
        }
        let Some((owner, names)) = cases else {
            return Ok(Test::Literals(literals));
        };
        if !literals.is_empty() {
            return Err(self.row_error("a case stands beside cases only", row.span));
        }
        if column.cases.is_empty() {
            column.cases = match prelude_cases(&owner) {
                Some(known) => known.map(str::to_owned).to_vec(),
                None => self.variant_cases(&owner),
            };
        }
        if (column.ty.as_ref())
            .is_some_and(|ty| is_scalar(ty) || matches!(ty, Type::String | Type::Str))
        {
            return Err(self
                .row_error(
                    "this value of the `match` is the value itself, no `Option` and no `Result`",
                    row.span,
                )
                .with_help(
                    "write a literal, a name or `_` for it; `v.pop()` gives the element, so take \
                     it with `if let Some(x) = v.pop() { … }` first",
                ));
        }
        let unknown =
            (names.iter()).find(|name| !column.cases.is_empty() && !column.cases.contains(name));
        if let Some(unknown) = unknown {
            return Err(self.row_error(
                format!("`{owner}::{unknown}` is no case of the other rows' type"),
                row.span,
            ));
        }
        Ok(Test::Cases(owner, names))
    }

    /// The cases of a variant of this file, in their order.
    fn variant_cases(&self, name: &str) -> Vec<String> {
        let word = |index: usize| match self.tokens.get(index).map(|token| &token.kind) {
            Some(TokenKind::Ident(word)) => word.as_str(),
            _ => "",
        };
        let Some(declared) = (1..self.tokens.len())
            .find(|index| word(*index) == name && word(index - 1) == "variant")
        else {
            return Vec::new();
        };
        let mut index = declared + 1;
        while !matches!(self.tokens[index].kind, TokenKind::LBrace | TokenKind::Eof) {
            index += 1;
        }
        let mut found = Vec::new();
        index += 1;
        while let Some(token) = self.tokens.get(index) {
            match &token.kind {
                TokenKind::RBrace | TokenKind::Eof => break,
                TokenKind::Ident(case) if self.tokens[index - 1].kind != TokenKind::At => {
                    found.push(case.clone());
                }
                TokenKind::LParen | TokenKind::LBrace => {
                    let Some(close) = self.closing_bracket(index) else {
                        break;
                    };
                    index = close;
                }
                _ => {}
            }
            index += 1;
        }
        found
    }

    /// Prove that the rows take every combination and that each can be reached.
    fn cover(&self, columns: &[Column], arms: &[Arm], span: Span) -> Result<(), Diagnostic> {
        let mut taken: Vec<Vec<&Test>> = Vec::new();
        let mut complete = None;
        for (index, arm) in arms.iter().enumerate() {
            if complete.is_some() {
                return Err(self.row_error(
                    "the rows before this one take every value, so it is never reached",
                    arm.row.span,
                ));
            }
            if arm.guard.is_some() || arm.row.range.is_some() {
                continue;
            }
            taken.extend(arm.row.choices.iter().map(|tests| tests.iter().collect()));
            if missing(&taken, columns, 0).is_none() {
                complete = Some(index);
            }
        }
        if let Some(rest) = missing(&taken, columns, 0) {
            return Err(Diagnostic::error(
                "SPX-P206",
                format!("the `match` has no row for `({})`", rest.join(", ")),
                span,
            )
            .at_path(&self.path)
            .with_help(format!(
                "add `({}) => …`, or `_ => …` for every combination that is left; a row with \
                 `if` or a range does not count",
                rest.join(", ")
            )));
        }
        Ok(())
    }

    /// The bindings that hold which case each value is and what it holds.
    fn read_cases(
        &mut self,
        columns: &mut [Column],
        arms: &[Arm],
        statements: &mut Vec<Statement>,
    ) -> Result<(), Diagnostic> {
        for (index, column) in columns.iter_mut().enumerate() {
            let mut owner = None;
            let mut tested: Vec<&String> = Vec::new();
            for test in arms
                .iter()
                .flat_map(|arm| &arm.row.choices)
                .map(|tests| &tests[index])
            {
                if let Test::Cases(name, names) = test {
                    owner = Some(name.clone());
                    for name in names {
                        if !tested.contains(&name) {
                            tested.push(name);
                        }
                    }
                }
            }
            let Some(owner) = owner else { continue };
            let span = column.value.span;
            let truth = |value| at(ExprKind::Bool(value), span);
            let Some(known) = prelude_cases(&owner) else {
                if column.cases.len() == 1 {
                    continue;
                }
                for name in tested {
                    let Some((_, pattern)) =
                        (column.patterns.iter()).find(|(case, _)| case == name)
                    else {
                        continue;
                    };
                    let flag = two_arms(
                        MatchMode::Value,
                        &column.value,
                        (pattern.clone(), truth(true)),
                        (MatchPattern::Wildcard { span }, truth(false)),
                    );
                    let flag = self.bind(flag, statements);
                    column.flags.push((name.clone(), flag));
                }
                continue;
            };
            let mut wanted: Vec<(&'static str, Span)> = Vec::new();
            for binding in arms.iter().flat_map(|arm| &arm.row.bindings) {
                if let (true, Source::Payload(case)) = (binding.column == index, &binding.source) {
                    if !wanted.iter().any(|(known, _)| known == case) {
                        wanted.push((*case, binding.span));
                    }
                }
            }
            let owns = |ty: &Type| !is_scalar(ty);
            let owned = matches!(&column.ty, Some(Type::Named { arguments, .. })
                if arguments.iter().any(owns));
            let mut payloads = Vec::new();
            for (case, at_name) in wanted {
                let Some(ty) = column.bound_type(&Source::Payload(case)) else {
                    return Err(self.unknown_payload(at_name));
                };
                let Some(other) = spare(&ty, span) else {
                    return Err(self.unknown_payload(at_name));
                };
                payloads.push((case, ty, other));
            }
            // What stays in the value is read first; the last one takes it.
            payloads.sort_by_key(|(_, ty, _)| owns(ty));
            if payloads.iter().filter(|(_, ty, _)| owns(ty)).count() > 1 {
                return Err(self
                    .row_error(
                        "the rows take a text out of both cases of one `Result`",
                        span,
                    )
                    .with_help(
                        "`match` that `Result` alone first, and the other values in its arms",
                    ));
            }
            let takes = payloads.last().is_some_and(|(_, ty, _)| owns(ty));
            let reads = match (owned, takes || !column.named) {
                (false, _) => MatchMode::Value,
                (true, true) => MatchMode::Borrow,
                (true, false) if payloads.is_empty() => MatchMode::Own,
                (true, false) => MatchMode::Borrow,
            };
            let [first, second] = known;
            let flag = two_arms(
                reads,
                &column.value,
                (case_pattern(&owner, first, None, span), truth(true)),
                (case_pattern(&owner, second, None, span), truth(false)),
            );
            let flag = self.bind(flag, statements);
            column.flags.push((second.to_owned(), not(flag.clone())));
            column.flags.push((first.to_owned(), flag));
            for (case, ty, other) in payloads {
                let mode = if owns(&ty) { MatchMode::Own } else { reads };
                let name = self.discard_name();
                let value = at(ExprKind::Var(name.clone()), span);
                let beside = if case == first { second } else { first };
                let mut held = (case_pattern(&owner, case, Some(&name), span), value);
                let mut spared = (case_pattern(&owner, beside, None, span), other);
                if case != first {
                    std::mem::swap(&mut held, &mut spared);
                }
                let read = two_arms(mode, &column.value, held, spared);
                let value = self.bind(read, statements);
                if let Some(Statement::Let { declared, .. }) = statements.last_mut() {
                    *declared = Some(ty.clone());
                }
                column.payloads.push((case, ty, value));
            }
        }
        Ok(())
    }

    fn unknown_payload(&self, span: Span) -> Diagnostic {
        self.row_error(
            "a row names a value whose type the source does not show here as a scalar or a \
             `string`",
            span,
        )
        .with_help(
            "give the `Option` or the `Result` a name with its type first, as in `let a: \
             Option<i64> = …;`, and `match (a, b)`; for any other type `match` one value at a time",
        )
    }
}

impl Column {
    fn bound_type(&self, source: &Source) -> Option<Type> {
        let ty = self.ty.as_ref()?;
        let case = match source {
            Source::Whole => return Some(ty.clone()),
            Source::Payload(case) => *case,
        };
        let Type::Named { name, arguments } = ty else {
            return None;
        };
        let index = match (name.as_str(), case) {
            ("Option", "Some") | ("Result", "Ok") => 0,
            ("Result", "Err") => 1,
            _ => return None,
        };
        arguments
            .get(index)
            .filter(|ty| is_scalar(ty) || matches!(ty, Type::String))
            .cloned()
    }

    /// The condition of `test`, none for one that every value passes.
    fn condition(&self, test: &Test) -> Option<Expr> {
        let terms: Vec<Expr> = match test {
            Test::Any => return None,
            Test::Cases(_, names) => {
                if !self.cases.is_empty() && self.cases.iter().all(|case| names.contains(case)) {
                    return None;
                }
                names
                    .iter()
                    .filter_map(|name| self.flags.iter().find(|(case, _)| case == name))
                    .map(|(_, flag)| flag.clone())
                    .collect()
            }
            Test::Literals(values) => values
                .iter()
                .map(|value| match &value.kind {
                    ExprKind::Bool(true) => self.value.clone(),
                    ExprKind::Bool(false) => not(self.value.clone()),
                    ExprKind::String(text) if self.ty == Some(Type::Str) => binary(
                        BinaryOp::Eq,
                        self.value.clone(),
                        at(ExprKind::BorrowedUtf8Literal(text.clone()), value.span),
                    ),
                    _ => binary(BinaryOp::Eq, self.value.clone(), value.clone()),
                })
                .collect(),
        };
        terms
            .into_iter()
            .reduce(|first, next| binary(BinaryOp::Or, first, next))
    }
}

/// The statements that give the names of a row their values.
fn named(columns: &[Column], bindings: &[Binding], generated: bool) -> Vec<Statement> {
    bindings
        .iter()
        .filter(|binding| binding.name != "_")
        .filter(|binding| generated || !is_generated_name(&binding.name))
        .map(|binding| {
            let column = &columns[binding.column];
            let value = match binding.source {
                Source::Whole => column.value.clone(),
                Source::Payload(case) => column
                    .payloads
                    .iter()
                    .find(|(known, _, _)| *known == case)
                    .map(|(_, _, value)| value.clone())
                    .expect("every named payload was read"),
            };
            Statement::Let {
                syntax: LetSyntax::Authored,
                name: binding.name.clone(),
                name_span: binding.span,
                mutable: false,
                declared: column
                    .bound_type(&binding.source)
                    .filter(|ty| is_scalar(ty) || matches!(ty, Type::String)),
                value: Expr {
                    span: binding.span,
                    ..value
                },
                span: binding.span,
            }
        })
        .collect()
}

/// The chain of the rows. The last one needs no test.
fn rows(columns: &[Column], arms: Vec<Arm>, span: Span) -> Expr {
    let last = arms.len() - 1;
    let mut chain: Option<Expr> = None;
    for (index, Arm { row, guard, value }) in arms.into_iter().enumerate().rev() {
        let mut body = as_block(value);
        if let ExprKind::Block { statements, .. } = &mut body.kind {
            let mut names = named(columns, &row.bindings, false);
            names.append(statements);
            *statements = names;
        }
        let Some(rest) = chain.take().filter(|_| index < last) else {
            chain = Some(body);
            continue;
        };
        let choices: Vec<Option<Expr>> = row
            .choices
            .iter()
            .map(|tests| {
                tests
                    .iter()
                    .zip(columns)
                    .filter_map(|(test, column)| column.condition(test))
                    .reduce(|first, next| binary(BinaryOp::And, first, next))
            })
            .collect();
        let tested = choices
            .into_iter()
            .collect::<Option<Vec<Expr>>>()
            .and_then(|choices| {
                choices
                    .into_iter()
                    .reduce(|first, next| binary(BinaryOp::Or, first, next))
            });
        let guard = match (row.range, guard) {
            (Some(range), Some(guard)) => Some(binary(BinaryOp::And, range, guard)),
            (range, guard) => range.or(guard),
        };
        let guard = guard.map(|guard| {
            let names = named(columns, &row.bindings, true);
            if names.is_empty() {
                guard
            } else {
                block(names, guard)
            }
        });
        let mut condition = match (tested, guard) {
            (Some(tested), Some(guard)) => binary(BinaryOp::And, tested, guard),
            (tested, guard) => tested
                .or(guard)
                .expect("a row that takes everything comes last"),
        };
        condition.span = row.span;
        let link = at(
            ExprKind::If {
                condition: Box::new(condition),
                then_branch: Box::new(body),
                else_branch: Box::new(rest),
            },
            span,
        );
        chain = Some(if index == 0 {
            link
        } else {
            block(Vec::new(), link)
        });
    }
    chain.expect("the rows take every value, so there is one")
}
