//! The patterns of the rows, one inside another.

use crate::ast::{Expr, ExprKind, MatchPattern, PatternLiteral, Span, Type};
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

use super::super::assertions::{is, type_arguments, word};
use super::super::for_loop::binary;
use super::super::lookahead::GenericClose;
use super::super::tuples;
use super::{at, literal, prelude_cases, Binding, Case, Column, Part, Row, Test};
use crate::ast::BinaryOp;
use crate::parser::Parser;

/// The bracket that closes the one at `open`.
pub(in crate::parser) fn closing(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            TokenKind::Eof => return None,
            _ => {}
        }
    }
    None
}

/// Whether the pattern in `start..end` has a pattern other than a name or `_`
/// inside a case, a variant field or a tuple. Record patterns in record
/// patterns are ordinary ones.
pub(in crate::parser) fn nested(tokens: &[Token], start: usize, end: usize) -> bool {
    let mut index = start;
    while index < end {
        let open = &tokens[index].kind;
        if !matches!(open, TokenKind::LParen | TokenKind::LBrace) {
            index += 1;
            continue;
        }
        let Some(close) = closing(tokens, index).filter(|close| *close < end) else {
            return false;
        };
        let named = index > start && word(tokens, index - 1).is_some();
        let parens = *open == TokenKind::LParen;
        if parens && !named {
            return true;
        }
        // The case of a variant, against the name of a record.
        let case = named && index > start + 1 && is(tokens, index - 2, &TokenKind::ColonColon);
        let mut part = index + 1;
        while part < close {
            let mut stop = part;
            while stop < close && !is(tokens, stop, &TokenKind::Comma) {
                stop = match tokens[stop].kind {
                    TokenKind::LParen | TokenKind::LBrace => match closing(tokens, stop) {
                        Some(end) => end + 1,
                        None => return false,
                    },
                    _ => stop + 1,
                };
            }
            let labelled = !parens && is(tokens, part + 1, &TokenKind::Colon);
            let value = if labelled { part + 2 } else { part };
            let plain = stop == value + 1
                && word(tokens, value)
                    .is_some_and(|word| !matches!(word, "true" | "false" | "None"));
            let record = !parens
                && !case
                && labelled
                && word(tokens, value).is_some()
                && is(tokens, value + 1, &TokenKind::LBrace)
                && !nested(tokens, value, stop);
            if stop > value && !plain && !record {
                return true;
            }
            part = stop + 1;
        }
        index = close + 1;
    }
    false
}

/// Whether an arm of the `match` whose `{` is before `first` has such a pattern.
pub(in crate::parser) fn nested_arms(
    tokens: &[Token],
    closes: &[GenericClose],
    first: usize,
) -> bool {
    any_arm(tokens, closes, first, |start, end, _| {
        nested(tokens, start, end)
    })
}

/// Whether an arm of the same `match` has a guard.
pub(in crate::parser) fn guarded_arms(
    tokens: &[Token],
    closes: &[GenericClose],
    first: usize,
) -> bool {
    any_arm(tokens, closes, first, |_, _, guarded| guarded)
}

/// Whether `asked` holds for the first and the last token of the pattern of an
/// arm, and whether a guard follows.
fn any_arm(
    tokens: &[Token],
    closes: &[GenericClose],
    first: usize,
    asked: impl Fn(usize, usize, bool) -> bool,
) -> bool {
    let mut start = first;
    while start < tokens.len() && !is(tokens, start, &TokenKind::RBrace) {
        let mut index = start;
        let mut end = None;
        while !is(tokens, index, &TokenKind::FatArrow) {
            index = match tokens.get(index).map(|token| &token.kind) {
                Some(TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket) => {
                    match closing(tokens, index) {
                        Some(close) => close + 1,
                        None => return false,
                    }
                }
                None | Some(TokenKind::Eof | TokenKind::RBrace) => return false,
                Some(TokenKind::Ident(word)) if word == "if" => {
                    end = end.or(Some(index));
                    index + 1
                }
                _ => index + 1,
            };
        }
        if asked(start, end.unwrap_or(index), end.is_some()) {
            return true;
        }
        index += 1;
        if is(tokens, index, &TokenKind::LBrace) {
            let Some(close) = closing(tokens, index) else {
                return false;
            };
            let ends = |index: usize| {
                !matches!(
                    tokens.get(index).map(|token| &token.kind),
                    Some(
                        TokenKind::Dot
                            | TokenKind::Plus
                            | TokenKind::Minus
                            | TokenKind::Star
                            | TokenKind::Slash
                            | TokenKind::Question
                    )
                )
            };
            if ends(close + 1) {
                start = close + 1 + usize::from(is(tokens, close + 1, &TokenKind::Comma));
                continue;
            }
        }
        // The comma of `Result<i64, string>::Ok { … }` ends no arm.
        let mut angles = 0usize;
        while angles != 0 || !is(tokens, index, &TokenKind::Comma) {
            if is(tokens, index, &TokenKind::Lt) && type_arguments(tokens, closes, index) {
                angles += 1;
            } else if is(tokens, index, &TokenKind::Gt) {
                angles = angles.saturating_sub(1);
            }
            index = match tokens.get(index).map(|token| &token.kind) {
                Some(TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket) => {
                    match closing(tokens, index) {
                        Some(close) => close + 1,
                        None => return false,
                    }
                }
                None | Some(TokenKind::Eof | TokenKind::RBrace) => return false,
                _ => index + 1,
            };
        }
        start = index + 1;
    }
    false
}

impl Parser {
    /// `(p, q)`, several of them with `|`, or `_`; without `tuple`, the pattern
    /// of one value.
    pub(super) fn row(&mut self, columns: &mut [Column], tuple: bool) -> Result<Row, Diagnostic> {
        let start = self.current().span;
        let mut row = Row {
            choices: Vec::new(),
            bindings: Vec::new(),
            range: None,
            span: start,
        };
        if !tuple {
            let test = self.test(&mut columns[0], &mut vec![0], &mut row, 0)?;
            row.choices.push(vec![test]);
            row.span = start.merge(self.previous_span());
        } else if matches!(&self.current().kind, TokenKind::Ident(word) if word == "_") {
            self.bump();
            row.choices
                .push(columns.iter().map(|_| Test::Any).collect());
            return Ok(row);
        } else {
            self.rows_of_tuple(columns, &mut row)?;
        }
        let mut seen = std::collections::BTreeSet::new();
        for binding in &row.bindings {
            if !seen.insert(binding.name.clone()) {
                return Err(self.row_error(
                    format!("the row names `{}` twice", binding.name),
                    binding.span,
                ));
            }
        }
        for binding in &row.bindings {
            let ty = column_at(columns, &binding.path).ty.clone();
            self.declare_type(&binding.name, ty);
        }
        Ok(row)
    }

    fn rows_of_tuple(&mut self, columns: &mut [Column], row: &mut Row) -> Result<(), Diagnostic> {
        let start = row.span;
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
                let index = tests.len();
                let Some(column) = columns.get_mut(index) else {
                    break;
                };
                tests.push(self.test(column, &mut vec![index], row, 0)?);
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
        if row.choices.len() > 1 && (!row.bindings.is_empty() || row.range.is_some()) {
            return Err(self.row_error(
                "rows joined with `|` cannot name a value: write a row for each",
                row.span,
            ));
        }
        Ok(())
    }

    /// One pattern for the value of `column`, which `path` names.
    fn test(
        &mut self,
        column: &mut Column,
        path: &mut Vec<usize>,
        row: &mut Row,
        depth: usize,
    ) -> Result<Test, Diagnostic> {
        if depth > 16 {
            let span = self.current().span;
            return Err(self.row_error("a pattern has at most 16 patterns inside each other", span));
        }
        let start = self.current().span;
        let named = row.bindings.len();
        let mut literals = Vec::new();
        let mut cases = Vec::new();
        let mut count = 0;
        loop {
            count += 1;
            match self.single(column, path, row, depth)? {
                Test::Literals(more) if cases.is_empty() => literals.extend(more),
                Test::Cases(more) if literals.is_empty() => cases.extend(more),
                whole if count == 1 && !self.at(&TokenKind::Pipe) => return Ok(whole),
                _ => {
                    return Err(self.row_error(
                        "`|` joins literals, or cases of one type",
                        start.merge(self.previous_span()),
                    ));
                }
            }
            if !self.take(&TokenKind::Pipe) {
                break;
            }
        }
        if count > 1 && row.bindings.len() > named {
            return Err(self.row_error(
                "patterns joined with `|` cannot name a value: write a row for each",
                start.merge(self.previous_span()),
            ));
        }
        Ok(if cases.is_empty() {
            Test::Literals(literals)
        } else {
            Test::Cases(cases)
        })
    }

    fn single(
        &mut self,
        column: &mut Column,
        path: &mut Vec<usize>,
        row: &mut Row,
        depth: usize,
    ) -> Result<Test, Diagnostic> {
        let token = self.current().clone();
        let next = self.tokens.get(self.cursor + 1).map(|token| &token.kind);
        match &token.kind {
            TokenKind::String(text) => {
                self.bump();
                return Ok(Test::Literals(vec![at(
                    ExprKind::String(text.clone()),
                    token.span,
                )]));
            }
            TokenKind::LParen => return self.tuple_test(column, path, row, depth),
            TokenKind::Ident(name) if next == Some(&TokenKind::ColonColon) => {
                self.bump();
                self.bump();
                let (case, _) = self.ident("variant case name in match pattern")?;
                return self.case_test(name, case, token.span, column, path, row, depth);
            }
            TokenKind::Ident(name)
                if matches!(name.as_str(), "Some" | "None" | "Ok" | "Err")
                    && !self.declares(name)
                    && (name == "None" || next == Some(&TokenKind::LParen)) =>
            {
                self.bump();
                let owner = if matches!(name.as_str(), "Some" | "None") {
                    "Option"
                } else {
                    "Result"
                };
                return self.case_test(owner, name.clone(), token.span, column, path, row, depth);
            }
            TokenKind::Ident(name) if next == Some(&TokenKind::LBrace) => {
                self.bump();
                self.bump();
                let known = Type::Named {
                    name: name.clone(),
                    arguments: Vec::new(),
                };
                if *column.ty.get_or_insert_with(|| known.clone()) != known {
                    return Err(self.row_error(
                        format!("this value of the `match` is no `{name}`"),
                        token.span,
                    ));
                }
                let fields = self.field_tests("", name, token.span, column, path, row, depth)?;
                return Ok(Test::Fields(fields));
            }
            _ => {}
        }
        let pattern = self.match_pattern_atom()?;
        let (pattern, range) = self.range_pattern(pattern)?;
        if let Some(range) = range {
            row.range = Some(match row.range.take() {
                Some(first) => binary(BinaryOp::And, first, range),
                None => range,
            });
        }
        match pattern {
            MatchPattern::Wildcard { .. } => Ok(Test::Any),
            MatchPattern::Binding { name, .. } if name == "_" => Ok(Test::Any),
            MatchPattern::Binding { name, span } => {
                if self.at(&TokenKind::LParen) {
                    return Err(self.row_error(format!("`{name}` is no case here"), span));
                }
                if column.popped.is_some() {
                    return Err(self.row_error(
                        "`v.pop()` in a `match` is `Some(x)` or `None`, and a name takes neither",
                        span,
                    ));
                }
                column.kept = true;
                row.bindings.push(Binding {
                    path: path.clone(),
                    name,
                    span,
                });
                Ok(Test::Any)
            }
            MatchPattern::Literal { value, span } => {
                self.literal_fits(column, &value, span)?;
                Ok(Test::Literals(vec![literal(value, span)]))
            }
            other => {
                Err(self.row_error("a row of this `match` takes no such pattern", other.span()))
            }
        }
    }

    fn literal_fits(
        &self,
        column: &Column,
        value: &PatternLiteral,
        span: Span,
    ) -> Result<(), Diagnostic> {
        match &column.ty {
            Some(ty @ Type::Named { .. }) => Err(self.row_error(
                format!(
                    "`{}` is no pattern for a value of `{ty}`",
                    super::spelled(&literal(*value, span))
                ),
                span,
            )),
            _ => Ok(()),
        }
    }

    /// `(p, q)` for a tuple inside another value, or `(p)`.
    fn tuple_test(
        &mut self,
        column: &mut Column,
        path: &mut Vec<usize>,
        row: &mut Row,
        depth: usize,
    ) -> Result<Test, Diagnostic> {
        let start = self.bump().span;
        let shape = match &column.ty {
            Some(Type::Named { name, arguments }) if arguments.is_empty() => tuples::parts(name),
            _ => None,
        };
        let Some(parts) = shape else {
            let test = self.test(column, path, row, depth + 1)?;
            if !self.take(&TokenKind::RParen) {
                return Err(self
                    .row_error(
                        "the source does not show that this value is a tuple of this size",
                        start.merge(self.current().span),
                    )
                    .with_help(
                        "give the value a name with its type first, as in `let p: (i64, i64) = …;`",
                    ));
            }
            return Ok(test);
        };
        let mut fields = Vec::new();
        for (index, (field, ty)) in parts.iter().enumerate() {
            let test = self.part_test(column, "", field, Some(ty.clone()), path, row, depth)?;
            fields.extend(test.map(|test| ((*field).to_owned(), test)));
            let last = index + 1 == parts.len();
            if !self.take(&TokenKind::Comma) && !last {
                break;
            }
        }
        if !self.take(&TokenKind::RParen) {
            return Err(self.row_error(
                format!("this tuple has {} values", parts.len()),
                start.merge(self.current().span),
            ));
        }
        Ok(Test::Fields(fields))
    }

    /// The pattern of one part, or nothing for `_`.
    #[allow(clippy::too_many_arguments)]
    fn part_test(
        &mut self,
        column: &mut Column,
        case: &str,
        field: &str,
        ty: Option<Type>,
        path: &mut Vec<usize>,
        row: &mut Row,
        depth: usize,
    ) -> Result<Option<Test>, Diagnostic> {
        let next = self.tokens.get(self.cursor + 1).map(|token| &token.kind);
        if matches!(&self.current().kind, TokenKind::Ident(word) if word == "_")
            && next != Some(&TokenKind::Pipe)
        {
            self.bump();
            return Ok(None);
        }
        let span = self.current().span;
        let known = (column.parts.iter()).position(|part| part.case == case && part.field == field);
        let index = known.unwrap_or_else(|| {
            // `read_column` gives it its value.
            let value = at(ExprKind::Bool(false), span);
            column.parts.push(Part {
                case: case.to_owned(),
                field: field.to_owned(),
                span,
                column: Column::new(value, ty, true),
            });
            column.parts.len() - 1
        });
        path.push(index);
        let test = self.test(&mut column.parts[index].column, path, row, depth + 1);
        path.pop();
        test.map(Some)
    }

    /// What stands behind the name of a case.
    #[allow(clippy::too_many_arguments)]
    fn case_test(
        &mut self,
        owner: &str,
        case: String,
        span: Span,
        column: &mut Column,
        path: &mut Vec<usize>,
        row: &mut Row,
        depth: usize,
    ) -> Result<Test, Diagnostic> {
        let holds_cases = match &column.ty {
            None => true,
            Some(Type::Named { name, .. }) => name == owner,
            Some(_) => false,
        };
        if !holds_cases || (!column.owner.is_empty() && column.owner != owner) {
            let ty = column
                .ty
                .as_ref()
                .map_or_else(|| column.owner.clone(), Type::to_string);
            return Err(self.row_error(
                format!("this value of the `match` is `{ty}`, not `{owner}`"),
                span,
            ));
        }
        if column.owner.is_empty() {
            owner.clone_into(&mut column.owner);
            column.cases = match prelude_cases(owner) {
                Some(known) => known.map(str::to_owned).to_vec(),
                None => self.variant_cases(owner),
            };
            if column.ty.is_none() && prelude_cases(owner).is_none() {
                column.ty = Some(Type::Named {
                    name: owner.to_owned(),
                    arguments: Vec::new(),
                });
            }
        }
        if !column.cases.contains(&case) {
            return Err(
                self.row_error(format!("`{owner}` of this file has no case `{case}`"), span)
            );
        }
        if !column.tested.contains(&case) {
            column.tested.push(case.clone());
        }
        let fields = if self.take(&TokenKind::LParen) {
            let declared = self.case_fields(owner, &case, column.ty.as_ref());
            let mut fields = Vec::new();
            for (index, (field, ty)) in declared.iter().enumerate() {
                let test = self.part_test(column, &case, field, ty.clone(), path, row, depth)?;
                fields.extend(test.map(|test| (field.clone(), test)));
                if !self.take(&TokenKind::Comma) && index + 1 != declared.len() {
                    break;
                }
            }
            if !self.take(&TokenKind::RParen) {
                return Err(self.row_error(
                    format!("the case `{case}` holds {} values", declared.len()),
                    span.merge(self.current().span),
                ));
            }
            fields
        } else if self.take(&TokenKind::LBrace) {
            self.field_tests(&case, owner, span, column, path, row, depth)?
        } else {
            Vec::new()
        };
        Ok(Test::Cases(vec![Case { name: case, fields }]))
    }

    /// `field: pattern, name, …` up to the `}`.
    #[allow(clippy::too_many_arguments)]
    fn field_tests(
        &mut self,
        case: &str,
        owner: &str,
        span: Span,
        column: &mut Column,
        path: &mut Vec<usize>,
        row: &mut Row,
        depth: usize,
    ) -> Result<Vec<(String, Test)>, Diagnostic> {
        let declared = if case.is_empty() {
            self.record_parts(owner)
        } else {
            self.case_fields(owner, case, column.ty.as_ref())
        };
        let mut fields: Vec<(String, Test)> = Vec::new();
        while !self.at(&TokenKind::RBrace) {
            if self.at_range_dots() {
                self.bump();
                self.bump();
                break;
            }
            let (field, field_span) = self.ident("pattern field name")?;
            let Some((_, ty)) = declared.iter().find(|(name, _)| *name == field) else {
                let words: Vec<&str> = declared.iter().map(|(name, _)| name.as_str()).collect();
                return Err(self
                    .row_error(format!("`{owner}` has no field `{field}` here"), field_span)
                    .with_help(format!("the fields are: {}", words.join(", "))));
            };
            if fields.iter().any(|(name, _)| *name == field) {
                return Err(self.row_error(format!("the field `{field}` stands twice"), field_span));
            }
            if !self.take(&TokenKind::Colon) {
                // `{ need }` names the field: read the name as its pattern.
                self.cursor -= 1;
            }
            let test = self.part_test(column, case, &field, ty.clone(), path, row, depth)?;
            fields.extend(test.map(|test| (field, test)));
            if !self.take(&TokenKind::Comma) {
                break;
            }
        }
        if !self.take(&TokenKind::RBrace) {
            return Err(self.row_error(
                "expected `}` after the fields of a pattern",
                span.merge(self.current().span),
            ));
        }
        Ok(fields)
    }

    /// The index of the first token of `variant name`.
    fn variant_opens(&self, name: &str) -> Option<usize> {
        let declared = (1..self.tokens.len()).find(|index| {
            word(&self.tokens, *index) == Some(name)
                && word(&self.tokens, index - 1) == Some("variant")
        })?;
        is(&self.tokens, declared + 1, &TokenKind::LBrace).then_some(declared + 1)
    }

    /// The cases of a variant of this file and the token after each name.
    fn declared_cases(&self, name: &str) -> Vec<(String, usize)> {
        let mut found = Vec::new();
        let Some(open) = self.variant_opens(name) else {
            return found;
        };
        let mut index = open + 1;
        while let Some(token) = self.tokens.get(index) {
            match &token.kind {
                TokenKind::RBrace | TokenKind::Eof => break,
                TokenKind::Ident(case) if self.tokens[index - 1].kind != TokenKind::At => {
                    found.push((case.clone(), index + 1));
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

    pub(super) fn variant_cases(&self, name: &str) -> Vec<String> {
        let cases = self.declared_cases(name).into_iter();
        cases.map(|(case, _)| case).collect()
    }

    /// The fields of a case and their types, in the order of the declaration.
    pub(super) fn case_fields(
        &mut self,
        owner: &str,
        case: &str,
        ty: Option<&Type>,
    ) -> Vec<(String, Option<Type>)> {
        if prelude_cases(owner).is_some() {
            let argument = |index: usize| match ty {
                Some(Type::Named { arguments, .. }) => arguments.get(index).cloned(),
                _ => None,
            };
            return match case {
                "Some" | "Ok" => vec![("value".to_owned(), argument(0))],
                "Err" => vec![("error".to_owned(), argument(1))],
                _ => Vec::new(),
            };
        }
        let cases = self.declared_cases(owner).into_iter();
        let Some((_, open)) = { cases }.find(|(name, _)| name == case) else {
            return Vec::new();
        };
        self.declared_parts(open)
    }

    /// The fields of a record of this file.
    pub(super) fn record_parts(&mut self, name: &str) -> Vec<(String, Option<Type>)> {
        if let Some(parts) = tuples::parts(name) {
            let parts = parts.into_iter();
            return parts
                .map(|(field, ty)| (field.to_owned(), Some(ty)))
                .collect();
        }
        match self.record_opens(name) {
            Some(open) => self.declared_parts(open),
            None => Vec::new(),
        }
    }

    /// `field: Type, …` after the `{` at `open`.
    fn declared_parts(&mut self, open: usize) -> Vec<(String, Option<Type>)> {
        let mut found = Vec::new();
        if !is(&self.tokens, open, &TokenKind::LBrace) {
            return found;
        }
        let Some(close) = self.closing_bracket(open) else {
            return found;
        };
        let cursor = self.cursor;
        let mut index = open + 1;
        while index < close {
            let name = word(&self.tokens, index).map(str::to_owned);
            if let (Some(name), true) = (name, is(&self.tokens, index + 1, &TokenKind::Colon)) {
                self.cursor = index + 2;
                let ty = self.ty().ok();
                index = self.cursor.max(index + 2);
                found.push((name, ty));
                continue;
            }
            if is(&self.tokens, index, &TokenKind::LParen) {
                index = self.closing_bracket(index).unwrap_or(close);
            }
            index += 1;
        }
        self.cursor = cursor;
        found
    }
}

/// The column that `path` names.
pub(super) fn column_at<'a>(columns: &'a [Column], path: &[usize]) -> &'a Column {
    let (first, parts) = path.split_first().expect("a path starts at a column");
    parts
        .iter()
        .fold(&columns[*first], |column, part| &column.parts[*part].column)
}

/// The condition that a literal of a row stands for.
pub(super) fn equals(place: &Expr, view: bool, value: &Expr) -> Expr {
    match &value.kind {
        ExprKind::Bool(true) => place.clone(),
        ExprKind::Bool(false) => super::not(place.clone()),
        ExprKind::String(text) if view => binary(
            BinaryOp::Eq,
            place.clone(),
            at(ExprKind::BorrowedUtf8Literal(text.clone()), value.span),
        ),
        _ => binary(BinaryOp::Eq, place.clone(), value.clone()),
    }
}
