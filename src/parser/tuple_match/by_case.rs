//! The rows of a `match` over one value as one arm for each case, where a case
//! holds data that has an owner (#3054):
//!
//! ```text
//! match withdraw(a, 30) {                 match withdraw(a, 30) {
//!     Ok(a) => a.balance,                     Ok(a) => a.balance,
//!     Err(Bank::NoFunds { need }) => need,    Err(_if1) => { …the rows of `Err` over `_if1`… },
//!     Err(Bank::NoAccount) => 0,          }
//! }
//! ```
//!
//! The arm of a case takes what the case holds, so an owner moves once. The
//! rows of a case keep their order and are the chain of `lowering` over the
//! names that the arm binds. A row for several cases, such as `_`, stands in
//! the arm of each case that the rows before it leave open, where it is short.

use crate::ast::{Expr, ExprKind, MatchArm, MatchMode, Span, Statement, Type};
use crate::diagnostic::Diagnostic;

use super::patterns::column_at;
use super::{at, block, lowering, prelude_cases, Arm, Case, Column, Coverage, Part, Row, Test};
use crate::parser::inferred::rename;
use crate::parser::Parser;

/// The most nodes of a value that stands in the arm of more than one case.
const SHORT: usize = 48;

/// Whether `value` may stand in more than one arm.
pub(in crate::parser) fn short(value: &Expr) -> bool {
    let mut nodes = 0;
    value.visit_all_nodes(&mut |_| nodes += 1);
    nodes <= SHORT
}

/// The arms that take each case, with the tests of what the case holds.
type Taken = Vec<(usize, Vec<Vec<Test>>)>;

/// The tests of the parts `held` in a row that names a case.
fn tests_of(held: &[&Part], given: &Case) -> Vec<Test> {
    held.iter()
        .map(|part| {
            let mut fields = given.fields.iter();
            fields
                .find(|(field, _)| *field == part.field)
                .map_or(Test::Any, |(_, test)| test.clone())
        })
        .collect()
}

/// The rows of `case` up to the one that takes what is left of it, or nothing
/// where a row names the whole value.
fn taken(column: &Column, case: &str, arms: &[Arm]) -> Option<Taken> {
    let held: Vec<&Part> = (column.parts.iter())
        .filter(|part| part.case == case)
        .collect();
    let heads: Vec<&Column> = held.iter().map(|part| &part.column).collect();
    let any = Test::Any;
    let mut found = Taken::new();
    for (index, arm) in arms.iter().enumerate() {
        let mut choices = Vec::new();
        for tests in &arm.row.choices {
            match tests.as_slice() {
                [Test::Any] if arm.row.bindings.is_empty() && arm.row.range.is_none() => {
                    choices.push(held.iter().map(|_| Test::Any).collect());
                }
                [Test::Cases(cases)] => {
                    let cases = cases.iter().filter(|given| given.name == case);
                    choices.extend(cases.map(|given| tests_of(&held, given)));
                }
                _ => return None,
            }
        }
        if choices.is_empty() {
            continue;
        }
        found.push((index, choices));
        let sure: Vec<Vec<&Test>> = found
            .iter()
            .filter(|(index, _)| arms[*index].guard.is_none() && arms[*index].row.range.is_none())
            .flat_map(|(_, choices)| choices.iter().map(|tests| tests.iter().collect()))
            .collect();
        let mut coverage = Coverage {
            any: &any,
            steps: 0,
        };
        if coverage.missing(&sure, &heads).is_none() {
            break;
        }
    }
    Some(found)
}

impl Parser {
    /// Whether the names of `lowering` cannot hold what a case of `column`
    /// holds.
    fn holds_owner(&mut self, column: &Column) -> bool {
        if column.popped.is_some() {
            return false;
        }
        let mut texts = 0;
        for part in &column.parts {
            let ty = part.column.ty.clone();
            let text = ty == Some(Type::String);
            texts += usize::from(text);
            let direct = !column.owner.is_empty()
                && match &ty {
                    None => true,
                    Some(Type::String) => prelude_cases(&column.owner).is_none() || texts > 1,
                    Some(ty) => {
                        let same = matches!(ty, Type::Named { name, .. } if *name == column.owner);
                        self.owns_text(ty, 0) || !same && self.spare(ty, &column.value, 0).is_none()
                    }
                };
            if direct || self.holds_owner(&part.column) {
                return true;
            }
        }
        false
    }

    /// The rows over one value, or over the values that a case holds.
    pub(super) fn chain(
        &mut self,
        mut columns: Vec<Column>,
        arms: Vec<Arm>,
        mode: MatchMode,
        span: Span,
        mut statements: Vec<Statement>,
    ) -> Result<Expr, Diagnostic> {
        if let [column] = columns.as_mut_slice() {
            let held = std::slice::from_ref(&*column);
            // The test of a guard must not take a text away from the rows.
            let guarded = arms.iter().any(|arm| {
                let mut bindings = arm.row.bindings.iter();
                arm.guard.is_some()
                    && bindings
                        .any(|binding| column_at(held, &binding.path).ty == Some(Type::String))
            });
            if mode == MatchMode::Borrow || guarded || self.holds_owner(column) {
                if let Some(value) = self.by_case(column, &arms, mode, span, &mut statements)? {
                    return Ok(value);
                }
                if mode == MatchMode::Borrow {
                    return Err(self.unknown_part(span));
                }
            }
        }
        for column in &mut columns {
            self.read_column(column, &mut statements)?;
        }
        let chain = lowering::rows(&columns, arms, span);
        Ok(if statements.is_empty() {
            chain
        } else {
            Expr {
                span,
                ..block(statements, chain)
            }
        })
    }

    fn by_case(
        &mut self,
        column: &mut Column,
        arms: &[Arm],
        mode: MatchMode,
        span: Span,
        statements: &mut Vec<Statement>,
    ) -> Result<Option<Expr>, Diagnostic> {
        if column.owner.is_empty() || column.popped.is_some() {
            return Ok(None);
        }
        for part in &column.parts {
            // A text of a node is no text of its own.
            let key = (column.owner.clone(), part.case.clone(), part.field.clone());
            if self.strings.node_texts.contains(&key) {
                return Ok(None);
            }
        }
        let mut cases = Vec::with_capacity(column.cases.len());
        let mut uses = vec![0usize; arms.len()];
        for case in &column.cases {
            let Some(rows) = taken(column, case, arms) else {
                return Ok(None);
            };
            for (index, _) in &rows {
                uses[*index] += 1;
            }
            cases.push((case.clone(), rows));
        }
        for (arm, uses) in arms.iter().zip(&uses) {
            if *uses == 0 {
                return Err(self.row_error(
                    "the rows before this one take every value, so it is never reached",
                    arm.row.span,
                ));
            }
            if *uses > 1 && !(short(&arm.value) && arm.guard.as_ref().is_none_or(short)) {
                return Ok(None);
            }
        }
        // In the order of the rows, as a person writes the arms.
        cases.sort_by_key(|(_, rows)| rows.first().map(|(index, _)| *index));
        let owned = (column.ty.clone()).is_some_and(|ty| self.owns_text(&ty, 0));
        let mut outer = Vec::with_capacity(cases.len());
        for (case, rows) in cases {
            let rows = rows
                .into_iter()
                .map(|(index, choices)| {
                    let arm = &arms[index];
                    Arm {
                        row: Row {
                            choices,
                            bindings: arm.row.bindings.clone(),
                            range: arm.row.range.clone(),
                            span: arm.row.span,
                        },
                        guard: arm.guard.clone(),
                        value: arm.value.clone(),
                    }
                })
                .collect();
            outer.push(self.case_arm(column, &case, rows, owned, span)?);
        }
        // Nothing reads the value a second time.
        let mut scrutinee = column.value.clone();
        if let (true, Some(Statement::Let { value, .. })) = (column.named, statements.pop()) {
            scrutinee = value;
        }
        let mode = self.settle_match_mode(mode, &scrutinee, &mut outer);
        Ok(Some(at(
            ExprKind::Match {
                mode,
                scrutinee: Box::new(scrutinee),
                arms: outer,
            },
            span,
        )))
    }

    /// The arm of `case`, whose rows are `rows`.
    fn case_arm(
        &mut self,
        column: &mut Column,
        case: &str,
        mut rows: Vec<Arm>,
        owned: bool,
        span: Span,
    ) -> Result<MatchArm, Diagnostic> {
        let mut names = Vec::new();
        let mut columns = Vec::new();
        let mut from = Vec::new();
        for (index, part) in column.parts.iter_mut().enumerate() {
            if part.case != case {
                continue;
            }
            let named = |row: &Arm| {
                let mut bindings = row.row.bindings.iter();
                bindings
                    .find(|binding| binding.path[1..] == [index])
                    .map(|binding| binding.name.clone())
            };
            // Rows that agree on a name give it to the arm.
            let agreed = rows
                .first()
                .and_then(named)
                .filter(|name| rows.iter().all(|row| named(row).as_ref() == Some(name)));
            let name = agreed.unwrap_or_else(|| self.discard_name());
            for row in &mut rows {
                let Some(old) = named(row).filter(|old| *old != name) else {
                    continue;
                };
                let values = [row.row.range.as_mut(), row.guard.as_mut()].into_iter();
                for value in values.flatten().chain([&mut row.value]) {
                    rename(value, &old, &name);
                }
            }
            let value = at(ExprKind::Var(name.clone()), part.span);
            let inner = std::mem::replace(
                &mut part.column,
                Column::new(value.clone(), part.column.ty.clone(), true),
            );
            self.declare_type(&name, inner.ty.clone());
            columns.push(Column {
                value,
                named: false,
                ..inner
            });
            names.push((part.field.clone(), name));
            from.push(index);
        }
        for row in &mut rows {
            // What an arm binds whole has its name already.
            row.row.bindings.retain(|binding| binding.path.len() > 2);
            for binding in &mut row.row.bindings {
                let mut held = from.iter();
                let place = held.position(|index| *index == binding.path[1]);
                binding.path.remove(0);
                binding.path[0] = place.expect("a binding is in a part of its case");
            }
        }
        let held: Vec<(&str, &str)> = names
            .iter()
            .map(|(field, name)| (field.as_str(), name.as_str()))
            .collect();
        let pattern = self.whole_case(&column.owner, case, &held, span);
        let plain = matches!(&rows[..], [row]
            if row.row.bindings.is_empty() && row.guard.is_none() && row.row.range.is_none());
        let value = if plain {
            rows.pop().expect("one row").value
        } else {
            let mode = if owned {
                MatchMode::Own
            } else {
                MatchMode::Value
            };
            self.chain(columns, rows, mode, span, Vec::new())?
        };
        Ok(MatchArm {
            pattern,
            guard: None,
            span: span.merge(value.span),
            value,
        })
    }
}
