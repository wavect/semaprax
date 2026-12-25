//! The names that hold what the rows look at, and the chain of the rows.

use crate::ast::expression_statement::is_generated_name;
use crate::ast::{
    BinaryOp, Expr, ExprKind, FieldInitializer, LetSyntax, MatchMode, MatchPattern,
    MatchPatternField, Span, Statement, Type,
};
use crate::diagnostic::Diagnostic;

use super::super::casts::is_scalar;
use super::super::for_loop::binary;
use super::super::prelude_constructor::positional;
use super::patterns::{column_at, equals};
use super::{as_block, at, block, not, prelude_cases, two_arms, Arm, Binding, Column, Test};
use crate::parser::Parser;

fn plain_type(ty: &Type) -> Option<&str> {
    match ty {
        Type::Named { name, arguments } if arguments.is_empty() => Some(name),
        _ => None,
    }
}

impl Parser {
    /// Whether a value of `ty` certainly owns a text.
    pub(super) fn owns_text(&mut self, ty: &Type, depth: usize) -> bool {
        match ty {
            Type::String => true,
            Type::Named { arguments, .. } if !arguments.is_empty() => arguments
                .iter()
                .any(|argument| self.owns_text(argument, depth + 1)),
            Type::Named { name, .. } if depth < 4 => {
                let mut fields: Vec<(String, String, Option<Type>)> = Vec::new();
                for (field, ty) in self.record_parts(name) {
                    fields.push((String::new(), field, ty));
                }
                for case in self.variant_cases(name) {
                    for (field, ty) in self.case_fields(name, &case, None) {
                        fields.push((case.clone(), field, ty));
                    }
                }
                fields.into_iter().any(|(case, field, ty)| {
                    let key = (name.clone(), case, field);
                    !self.strings.node_texts.contains(&key)
                        && ty.is_some_and(|ty| self.owns_text(&ty, depth + 1))
                })
            }
            _ => false,
        }
    }

    /// A value of `ty` in place of one that is not there, beside `whole`, the
    /// value that would hold it.
    pub(super) fn spare(&mut self, ty: &Type, whole: &Expr, depth: usize) -> Option<Expr> {
        let span = whole.span;
        match ty {
            Type::String => return Some(at(ExprKind::String(String::new()), span)),
            Type::F32 => return Some(at(ExprKind::Float32(0), span)),
            _ => {}
        }
        if let Some(value) = super::super::owned_arms::unused(ty, span) {
            return Some(value);
        }
        let name = plain_type(ty)?.to_owned();
        if depth > 3 {
            return None;
        }
        let parts = self.record_parts(&name);
        if !parts.is_empty() {
            let fields = self.spare_fields(parts, whole, depth)?;
            return Some(at(
                ExprKind::ConstructRecord {
                    type_name: name,
                    type_span: span,
                    type_arguments: Vec::new(),
                    fields,
                },
                span,
            ));
        }
        let mut cases: Vec<(String, Vec<(String, Option<Type>)>)> = Vec::new();
        for case in self.variant_cases(&name) {
            let fields = self.case_fields(&name, &case, None);
            cases.push((case, fields));
        }
        cases.sort_by_key(|(_, fields)| !fields.is_empty());
        let (case, fields) = cases.into_iter().next()?;
        let fields = self.spare_fields(fields, whole, depth)?;
        Some(at(
            ExprKind::ConstructVariant {
                type_name: name,
                type_span: span,
                type_arguments: Vec::new(),
                case_name: case,
                case_span: span,
                fields,
            },
            span,
        ))
    }

    fn spare_fields(
        &mut self,
        parts: Vec<(String, Option<Type>)>,
        whole: &Expr,
        depth: usize,
    ) -> Option<Vec<FieldInitializer>> {
        let mut fields = Vec::with_capacity(parts.len());
        for (field, ty) in parts {
            fields.push(positional(&field, self.spare(&ty?, whole, depth + 1)?));
        }
        Some(fields)
    }

    /// The bindings that hold which case the value is and what it holds.
    pub(super) fn read_column(
        &mut self,
        column: &mut Column,
        statements: &mut Vec<Statement>,
    ) -> Result<(), Diagnostic> {
        let span = column.value.span;
        if let Some(held) = column.popped.take() {
            let some = column.value.clone();
            column.flags.push(("None".to_owned(), not(some.clone())));
            column.flags.push(("Some".to_owned(), some));
            for part in &mut column.parts {
                part.column.value = held.clone();
                self.read_column(&mut part.column, statements)?;
            }
            return Ok(());
        }
        if column.owner.is_empty() {
            // The fields of a record are read where they are.
            for part in &mut column.parts {
                part.column.value = at(
                    ExprKind::Project {
                        base: Box::new(column.value.clone()),
                        field: part.field.clone(),
                        field_span: span,
                    },
                    span,
                );
                part.column.named = false;
                self.read_column(&mut part.column, statements)?;
            }
            return Ok(());
        }
        let owned = column.ty.clone().is_some_and(|ty| self.owns_text(&ty, 0));
        let mut reads = Vec::with_capacity(column.parts.len());
        let mut texts = 0;
        for (index, part) in column.parts.iter().enumerate() {
            let key = (column.owner.clone(), part.case.clone(), part.field.clone());
            let ty = (part.column.ty.clone()).filter(|_| !self.strings.node_texts.contains(&key));
            let Some(ty) = ty else {
                return Err(self.unknown_part(part.span));
            };
            let text = ty == Type::String;
            // The arms of a variant that owns a text yield numbers only.
            if text && prelude_cases(&column.owner).is_none() {
                return Err(self.unknown_part(part.span));
            }
            let same = plain_type(&ty).is_some_and(|name| name == column.owner);
            let other = if same {
                Some(column.value.clone())
            } else {
                self.spare(&ty, &column.value, 0)
            };
            let Some(other) = other.filter(|_| text || !self.owns_text(&ty, 0)) else {
                return Err(self.unknown_part(part.span));
            };
            texts += usize::from(text);
            reads.push((index, ty, other, text));
        }
        if texts > 1 {
            return Err(self
                .row_error("the rows take more than one text out of one value", span)
                .with_help(
                    "name the value in the row, or `match` it alone first with one arm for each \
                     case, and the other values in its arms",
                ));
        }
        let mode = if !owned {
            MatchMode::Value
        } else if texts == 0 && reads.is_empty() && column.named && !column.kept {
            MatchMode::Own
        } else {
            MatchMode::Borrow
        };
        self.read_flags(column, mode, statements);
        // What stays in the value is read first; the text leaves it last.
        reads.sort_by_key(|(.., text)| *text);
        for (index, ty, other, text) in reads {
            let mode = if text { MatchMode::Own } else { mode };
            let name = self.discard_name();
            let (case, field) = (
                column.parts[index].case.clone(),
                column.parts[index].field.clone(),
            );
            let held = self.whole_case(
                &column.owner,
                &case,
                &[(field.as_str(), name.as_str())],
                span,
            );
            let value = at(ExprKind::Var(name), span);
            let read = match prelude_cases(&column.owner) {
                Some(known) => {
                    let beside = if case == known[0] { known[1] } else { known[0] };
                    let spared = self.whole_case(&column.owner, beside, &[], span);
                    let arms = [(held, value), (spared, other)];
                    let [first, second] = if case == known[0] {
                        arms
                    } else {
                        let [first, second] = arms;
                        [second, first]
                    };
                    two_arms(mode, &column.value, first, second)
                }
                None => self.read_case(column, &case, mode, held, value, other),
            };
            let value = self.bind_typed(read, &ty, statements);
            column.parts[index].column.value = value;
        }
        for part in &mut column.parts {
            self.read_column(&mut part.column, statements)?;
        }
        Ok(())
    }

    /// Whether the value is each case that a row names.
    fn read_flags(
        &mut self,
        column: &mut Column,
        mode: MatchMode,
        statements: &mut Vec<Statement>,
    ) {
        let span = column.value.span;
        let truth = |value| at(ExprKind::Bool(value), span);
        if let Some([first, second]) = prelude_cases(&column.owner) {
            let flag = two_arms(
                mode,
                &column.value,
                (
                    self.whole_case(&column.owner, first, &[], span),
                    truth(true),
                ),
                (
                    self.whole_case(&column.owner, second, &[], span),
                    truth(false),
                ),
            );
            let flag = self.bind(flag, statements);
            column.flags.push((second.to_owned(), not(flag.clone())));
            column.flags.push((first.to_owned(), flag));
            return;
        }
        if column.cases.len() < 2 {
            return;
        }
        for case in column.tested.clone() {
            let held = self.whole_case(&column.owner, &case, &[], span);
            let flag = self.read_case(column, &case, mode, held, truth(true), truth(false));
            let flag = self.bind(flag, statements);
            column.flags.push((case, flag));
        }
    }

    /// `match value { held => this, … => other, }` over a variant of the file:
    /// `match own` has one arm for each case, the other modes a `_`.
    fn read_case(
        &mut self,
        column: &Column,
        case: &str,
        mode: MatchMode,
        held: MatchPattern,
        this: Expr,
        other: Expr,
    ) -> Expr {
        let span = column.value.span;
        let mut read = two_arms(
            mode,
            &column.value,
            (held, this),
            (MatchPattern::Wildcard { span }, other),
        );
        if mode == MatchMode::Value && column.cases.len() > 1 {
            return read;
        }
        if let ExprKind::Match { arms, .. } = &mut read.kind {
            let last = arms.pop().expect("two arms");
            for beside in column.cases.iter().filter(|beside| *beside != case) {
                let mut arm = last.clone();
                arm.pattern = self.whole_case(&column.owner, beside, &[], span);
                arms.push(arm);
            }
        }
        read
    }

    /// The pattern of a case, no field named but those of `held`.
    pub(super) fn whole_case(
        &mut self,
        owner: &str,
        case: &str,
        held: &[(&str, &str)],
        span: Span,
    ) -> MatchPattern {
        let mut unnamed = 0;
        let mut fields = Vec::new();
        for (name, _) in self.case_fields(owner, case, None) {
            let binding = match held.iter().find(|(field, _)| *field == name) {
                Some((_, binding)) => (*binding).to_owned(),
                None => {
                    // A pattern has one `_`.
                    unnamed += 1;
                    if unnamed == 1 {
                        "_".to_owned()
                    } else {
                        self.discard_name()
                    }
                }
            };
            fields.push(MatchPatternField {
                binding,
                name,
                name_span: span,
                binding_span: span,
                span,
            });
        }
        MatchPattern::Variant {
            type_name: owner.to_owned(),
            type_span: span,
            case_name: case.to_owned(),
            case_span: span,
            fields,
            span,
        }
    }

    /// `let _if1: T = value;`, and the name.
    pub(super) fn bind_typed(
        &mut self,
        value: Expr,
        ty: &Type,
        statements: &mut Vec<Statement>,
    ) -> Expr {
        let value = self.bind(value, statements);
        if let Some(Statement::Let { declared, .. }) = statements.last_mut() {
            *declared = Some(ty.clone());
        }
        value
    }
}

impl Column {
    /// The condition of `test`, none for one that every value passes.
    fn condition(&self, test: &Test) -> Option<Expr> {
        match test {
            Test::Any => None,
            Test::Literals(values) => {
                let view = self.ty == Some(Type::Str);
                any_of(values.iter().map(|value| equals(&self.value, view, value)))
            }
            Test::Fields(fields) => self.parts_hold("", fields),
            Test::Cases(cases) => {
                let named = |name: &String| {
                    cases.iter().any(|case| {
                        case.name == *name && self.parts_hold(name, &case.fields).is_none()
                    })
                };
                if self.cases.iter().all(named) {
                    return None;
                }
                any_of(cases.iter().filter_map(|case| {
                    let flag = (self.flags.iter())
                        .find(|(name, _)| *name == case.name)
                        .map(|(_, flag)| flag.clone());
                    both(flag, self.parts_hold(&case.name, &case.fields))
                }))
            }
        }
    }

    fn parts_hold(&self, case: &str, fields: &[(String, Test)]) -> Option<Expr> {
        fields.iter().fold(None, |held, (field, test)| {
            let part = self.part(case, field).expect("a pattern made its part");
            both(held, part.condition(test))
        })
    }
}

fn both(first: Option<Expr>, second: Option<Expr>) -> Option<Expr> {
    match (first, second) {
        (Some(first), Some(second)) => Some(binary(BinaryOp::And, first, second)),
        (first, second) => first.or(second),
    }
}

fn any_of(terms: impl Iterator<Item = Expr>) -> Option<Expr> {
    terms.reduce(|first, next| binary(BinaryOp::Or, first, next))
}

/// The statements that give the names of a row their values.
fn named(columns: &[Column], bindings: &[Binding], generated: bool) -> Vec<Statement> {
    bindings
        .iter()
        .filter(|binding| generated || !is_generated_name(&binding.name))
        .map(|binding| {
            let column = column_at(columns, &binding.path);
            Statement::Let {
                syntax: LetSyntax::Authored,
                name: binding.name.clone(),
                name_span: binding.span,
                mutable: false,
                declared: (column.ty.clone())
                    .filter(|ty| is_scalar(ty) || matches!(ty, Type::String)),
                value: Expr {
                    span: binding.span,
                    ..column.value.clone()
                },
                span: binding.span,
            }
        })
        .collect()
}

/// The chain of the rows. The last one needs no test.
pub(super) fn rows(columns: &[Column], arms: Vec<Arm>, span: Span) -> Expr {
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
        let choices: Option<Vec<Expr>> = row
            .choices
            .iter()
            .map(|tests| {
                tests
                    .iter()
                    .zip(columns)
                    .fold(None, |held, (test, column)| {
                        both(held, column.condition(test))
                    })
            })
            .collect();
        let tested = choices.and_then(|choices| any_of(choices.into_iter()));
        let guard = both(row.range, guard).map(|guard| {
            let names = named(columns, &row.bindings, true);
            if names.is_empty() {
                guard
            } else {
                block(names, guard)
            }
        });
        let mut condition = both(tested, guard).expect("a row that takes everything comes last");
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
