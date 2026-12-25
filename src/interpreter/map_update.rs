//! An entry of a `Map<string, i64>` changed by a constant or a name, run as one
//! operation.
//!
//! ```text
//! m = map_add(m, key, n);          m = map_set(m, key, n);
//! let v = map_get_or(m, key, d) + n; m = map_set(m, key, v);
//! ```
//!
//! The second line is what `m[key] = m.get_or(key, d) + n;` means, with the key
//! of a `str` copied into a name before it. Such a copy is made only for a key
//! that enters the map. A key and a number may also be fields of a row,
//! `rows[i].name` and `rows[i].amount` with a named index: that is what the
//! fields of the item of a `for borrow` loop are.
//!
//! As for the provided text functions, the operation is a shortcut and never an
//! authority. It answers only where the source would complete. Where the source
//! would fail, reach the step budget, or be watched node by node, it changes
//! nothing, and the source runs from its first step. The step count below is
//! that of the resolved source, so the first run of each place is one of the
//! source: a place whose entry or steps then differ stays with its source.

use super::call_operation::{self, CallOperation};
use super::string_operations::StringMapValue;
use super::vec_field::FieldRead;
use super::*;
use crate::hir::{ResolvedBinding, ResolvedStatement as Statement};
use crate::string_ops::StringOp;

/// The updates of one evaluation, by the address of their first statement.
pub(super) type Sites = HashMap<usize, Site>;

#[derive(Clone)]
pub(super) enum Site {
    Source,
    Untested(Arc<Update>),
    Agrees(Arc<Update>),
}

#[derive(Debug)]
enum Key {
    Literal(String),
    /// A `string` or a `str` with a name.
    Named(ValueId),
    /// A `string` of a row.
    Field(RowField),
}

/// `rows[index].field`, with what the declarations say about it.
#[derive(Debug)]
struct RowField {
    rows: ValueId,
    index: ValueId,
    read: FieldRead,
}

#[derive(Debug)]
enum Operand {
    Literal(i64),
    Named(ValueId),
    Field(RowField),
}

/// `+ n` or `- n`.
#[derive(Debug)]
struct Delta {
    subtracts: bool,
    amount: Operand,
}

#[derive(Debug)]
enum Change {
    Add(Operand),
    Set(Operand),
    /// `let v = map_get_or(m, key, fallback) <read>; m = map_set(m, key, v <stored>);`
    Read {
        copied_key: Option<ValueId>,
        bound: ValueId,
        fallback: Operand,
        read: Option<Delta>,
        stored: Option<Delta>,
    },
}

#[derive(Debug)]
pub(super) struct Update {
    map: ValueId,
    key: Key,
    change: Change,
    steps: usize,
    /// The first statement after the update.
    next: usize,
}

/// The entry that an update leaves, before anything is changed.
struct Entry {
    position: Result<usize, usize>,
    /// The value that `let v` binds.
    bound: i64,
    value: i64,
}

/// An update whose source runs, with what the operation would have left.
pub(super) struct Expected {
    site: usize,
    update: Arc<Update>,
    key: String,
    bound: i64,
    value: i64,
    entries: usize,
    steps: usize,
}

/// The whole name that `expression` reads.
fn name(expression: &ResolvedExpr) -> Option<&ValueId> {
    match &expression.kind {
        ResolvedExprKind::Place(place) if place.projections.is_empty() => Some(&place.root),
        _ => None,
    }
}

fn call(expression: &ResolvedExpr) -> Option<(StringOp, &[ResolvedExpr])> {
    let ResolvedExprKind::Call {
        callee,
        instance: None,
        type_arguments,
        args,
    } = &expression.kind
    else {
        return None;
    };
    let operation = match call_operation::of(callee.as_str())? {
        CallOperation::String(op) if type_arguments.is_empty() => op,
        CallOperation::Map(op) => op.legacy(type_arguments)?,
        _ => return None,
    };
    Some((operation, args))
}

/// The `str` that a lookup key copies, where nothing after it can end the view.
pub(super) fn viewed_key(op: StringOp, args: &[ResolvedExpr]) -> Option<&ResolvedExpr> {
    match (op, args) {
        (StringOp::MapHas, [_, key]) => crate::string_ops::conditions::view_source(key),
        (StringOp::MapGetOr, [_, key, fallback]) => {
            scalar(fallback)?;
            crate::string_ops::conditions::view_source(key)
        }
        _ => None,
    }
}

/// The field of a row of a named vector at a named index.
fn row_field(declarations: &hir::DeclarationIndex, expression: &ResolvedExpr) -> Option<RowField> {
    let ResolvedExprKind::VecFieldRead {
        element,
        field,
        bytes: false,
        args,
        ..
    } = &expression.kind
    else {
        return None;
    };
    let [rows, index] = args.as_slice() else {
        return None;
    };
    Some(RowField {
        rows: name(rows)?.clone(),
        index: name(index)?.clone(),
        read: FieldRead::of(declarations, element, field, false)?,
    })
}

/// An `i64` that [`scalar`] or a row gives, and the steps that evaluating it takes.
fn operand(
    declarations: &hir::DeclarationIndex,
    expression: &ResolvedExpr,
) -> Option<(Operand, usize)> {
    if expression.ty == ResolvedType::I64 {
        if let Some(field) = row_field(declarations, expression) {
            // The read and its index.
            return Some((Operand::Field(field), 2));
        }
    }
    scalar(expression)
}

/// An `i64` literal or name, and the steps that evaluating it takes.
fn scalar(expression: &ResolvedExpr) -> Option<(Operand, usize)> {
    match &expression.kind {
        ResolvedExprKind::Int(value) => Some((Operand::Literal(*value), 1)),
        ResolvedExprKind::Unary {
            op: UnaryOp::Neg,
            value,
        } => match &value.kind {
            ResolvedExprKind::Int(value) => Some((Operand::Literal(value.checked_neg()?), 2)),
            _ => None,
        },
        _ if expression.ty == ResolvedType::I64 => {
            Some((Operand::Named(name(expression)?.clone()), 1))
        }
        _ => None,
    }
}

/// A key and the steps that evaluating it takes.
fn key(declarations: &hir::DeclarationIndex, expression: &ResolvedExpr) -> Option<(Key, usize)> {
    if expression.ty != ResolvedType::String {
        return None;
    }
    if let ResolvedExprKind::String(text) = &expression.kind {
        return Some((Key::Literal(text.clone()), 1));
    }
    if let Some(name) = name(expression) {
        return Some((Key::Named(name.clone()), 1));
    }
    let (StringOp::FromStr, [view]) = call(expression)? else {
        return None;
    };
    if let Some(field) = row_field(declarations, view) {
        // The call, its operation, the read and its index.
        return Some((Key::Field(field), 4));
    }
    let name = match &view.kind {
        ResolvedExprKind::BorrowPlace { operation, place }
            if place.projections.is_empty()
                && crate::byte_ops::by_id(operation.as_str())
                    == Some(crate::byte_ops::ByteOp::StringAsStr) =>
        {
            &place.root
        }
        _ => name(view)?,
    };
    // The call, its operation and its operand.
    Some((Key::Named(name.clone()), 3))
}

/// `inner`, `inner + n` or `inner - n`, with the steps besides those of `inner`.
fn delta<'e>(
    declarations: &hir::DeclarationIndex,
    expression: &'e ResolvedExpr,
) -> Option<(&'e ResolvedExpr, Option<Delta>, usize)> {
    let ResolvedExprKind::Binary { op, left, right } = &expression.kind else {
        return Some((expression, None, 0));
    };
    let subtracts = match op {
        BinaryOp::Add => false,
        BinaryOp::Sub => true,
        _ => return None,
    };
    let (amount, steps) = operand(declarations, right)?;
    Some((left, Some(Delta { subtracts, amount }), 1 + steps))
}

/// The assignment to a `Map<string, i64>` that follows at most two `let`s.
fn target(statements: &[Statement], index: usize) -> Option<(usize, &ResolvedBinding)> {
    for (at, statement) in statements.iter().enumerate().skip(index).take(3) {
        match statement {
            Statement::Let { .. } => {}
            Statement::Assign {
                binding,
                field: None,
                ..
            } if binding.ty == ResolvedType::StringMap => return Some((at, binding)),
            _ => return None,
        }
    }
    None
}

/// Whether an update may start at `index`. It decides most statements by their
/// kind, without a search.
pub(super) fn starts(statements: &[Statement], index: usize) -> bool {
    target(statements, index).is_some()
}

fn recognise(
    declarations: &hir::DeclarationIndex,
    statements: &[Statement],
    tail: &ResolvedExpr,
    index: usize,
) -> Option<Update> {
    let (at, map_binding) = target(statements, index)?;
    let (op @ (StringOp::MapAdd | StringOp::MapSet), [owner, stored_key, amount]) =
        call(statements[at].value())?
    else {
        return None;
    };
    if name(owner)? != &map_binding.id {
        return None;
    }
    let (mut entry_key, key_steps) = key(declarations, stored_key)?;
    // The assigned call, its operation and the map.
    let mut steps = 3 + key_steps;
    let lets = &statements[index..at];
    let change = if lets.is_empty() {
        let (amount, amount_steps) = operand(declarations, amount)?;
        steps += amount_steps;
        if op == StringOp::MapAdd {
            Change::Add(amount)
        } else {
            Change::Set(amount)
        }
    } else {
        if op != StringOp::MapSet {
            return None;
        }
        let (copy, read) = match lets {
            [read] => (None, read),
            [copy, read] => (Some(copy), read),
            _ => return None,
        };
        let copied_key = match copy {
            None => None,
            Some(Statement::Let { binding, value, .. }) => {
                if !matches!(&entry_key, Key::Named(name) if *name == binding.id) {
                    return None;
                }
                // The name keeps no text here, so nothing may read it later.
                let needle = format!("{:?}", binding.id);
                if format!("{:?}{tail:?}", &statements[at + 1..]).contains(&needle) {
                    return None;
                }
                let (copied, copy_steps) = key(declarations, value)?;
                entry_key = copied;
                steps += copy_steps;
                Some(binding.id.clone())
            }
            Some(_) => return None,
        };
        let Statement::Let { binding, value, .. } = read else {
            return None;
        };
        let (lookup, read, read_steps) = delta(declarations, value)?;
        let (StringOp::MapGetOr, [map, read_key, fallback]) = call(lookup)? else {
            return None;
        };
        let (read_key, read_key_steps) = key(declarations, read_key)?;
        let same_key = match (&entry_key, &read_key) {
            (Key::Literal(stored), Key::Literal(read)) => stored == read,
            (Key::Named(stored), Key::Named(read)) => {
                stored == read || copied_key.as_ref() == Some(read)
            }
            (Key::Field(stored), Key::Field(read)) => stored.is(read),
            // The copied key is the text of the row.
            (Key::Field(_), Key::Named(read)) => copied_key.as_ref() == Some(read),
            _ => false,
        };
        let (bound, stored, stored_steps) = delta(declarations, amount)?;
        if name(map)? != name(owner)? || !same_key || name(bound)? != &binding.id {
            return None;
        }
        let (fallback, fallback_steps) = operand(declarations, fallback)?;
        // The read call and its operation; then the bound value. A borrowed map
        // operand takes no step.
        steps += 2 + read_key_steps + fallback_steps + read_steps + 1 + stored_steps;
        Change::Read {
            copied_key,
            bound: binding.id.clone(),
            fallback,
            read,
            stored,
        }
    };
    Some(Update {
        map: map_binding.id.clone(),
        key: entry_key,
        change,
        steps,
        next: at + 1,
    })
}

impl RowField {
    fn is(&self, other: &Self) -> bool {
        self.rows == other.rows && self.index == other.index && self.read == other.read
    }

    /// The field, checked as the source checks it. `None` where the source
    /// would refuse or fail.
    fn value<'v>(&self, environment: &'v Environment) -> Option<&'v Value> {
        let Value::Vec(rows) = environment.get(&self.rows)? else {
            return None;
        };
        let Value::Usize(index) = environment.get(&self.index)? else {
            return None;
        };
        if !self.read.reads_record(&rows.element) {
            return None;
        }
        match rows.values.get(usize::try_from(*index).ok()?)? {
            Value::Record(row) => self.read.value(row),
            _ => None,
        }
    }
}

impl Operand {
    fn value(&self, environment: &Environment) -> Option<i64> {
        match self {
            Self::Literal(value) => Some(*value),
            Self::Named(name) => match environment.get(name)? {
                Value::Int(value) => Some(*value),
                _ => None,
            },
            Self::Field(field) => match field.value(environment)? {
                Value::Int(value) => Some(*value),
                _ => None,
            },
        }
    }
}

impl Delta {
    /// `value` changed by this amount, unless it overflows.
    fn of(
        delta: Option<&Self>,
        value: i64,
        amount: impl Fn(&Operand) -> Option<i64>,
    ) -> Option<i64> {
        match delta {
            None => Some(value),
            Some(Self {
                subtracts: false,
                amount: by,
            }) => value.checked_add(amount(by)?),
            Some(Self {
                subtracts: true,
                amount: by,
            }) => value.checked_sub(amount(by)?),
        }
    }
}

impl Update {
    fn key<'v>(&'v self, environment: &'v Environment) -> Option<&'v str> {
        match &self.key {
            Key::Literal(text) => Some(text),
            Key::Named(name) => match environment.get(name)? {
                Value::String(text) => Some(text),
                Value::BorrowedStr(text) => std::str::from_utf8(text.bytes.as_ref()).ok(),
                _ => None,
            },
            Key::Field(field) => match field.value(environment)? {
                Value::String(text) => Some(text),
                _ => None,
            },
        }
    }

    fn map<'v>(&self, environment: &'v Environment) -> Option<&'v StringMapValue> {
        match environment.get(&self.map)? {
            Value::Map(map) => Some(map),
            _ => None,
        }
    }

    /// What the update leaves. `None` where its source would fail.
    fn entry(&self, environment: &Environment, key: &str) -> Option<Entry> {
        let map = self.map(environment)?;
        let position = map.position(key);
        let held = match position {
            Ok(index) => Some(map.held(index)?),
            Err(_) if map.is_full() => return None,
            Err(_) => None,
        };
        let (bound, value) = match &self.change {
            Change::Set(value) => (0, value.value(environment)?),
            Change::Add(by) => {
                let by = by.value(environment)?;
                (0, held.map_or(Some(by), |held| held.checked_add(by))?)
            }
            Change::Read {
                bound: name,
                fallback,
                read,
                stored,
                ..
            } => {
                let fallback = fallback.value(environment)?;
                let bound = Delta::of(read.as_ref(), held.unwrap_or(fallback), |by| {
                    by.value(environment)
                })?;
                let value = Delta::of(stored.as_ref(), bound, |by| match by {
                    Operand::Named(by) if by == name => Some(bound),
                    by => by.value(environment),
                })?;
                (bound, value)
            }
        };
        Some(Entry {
            position,
            bound,
            value,
        })
    }

    /// Change the entry and bind the names of the source. `None` changes nothing.
    fn run(&self, environment: &mut Environment) -> Option<()> {
        let key = self.key(environment)?;
        let entry = self.entry(environment, key)?;
        let inserted = match entry.position {
            Ok(_) => None,
            Err(_) => Some(string_operations::joined_text(&[key]).ok()?),
        };
        let Value::Map(owner) = environment.get_mut(&self.map)? else {
            return None;
        };
        let map = Arc::get_mut(owner)?;
        match (entry.position, inserted) {
            (Ok(index), _) => map.replace(index, entry.value)?,
            (Err(index), Some(key)) => map.insert(index, key, entry.value)?,
            (Err(_), None) => return None,
        }
        if let Change::Read {
            copied_key, bound, ..
        } = &self.change
        {
            if let Some(name) = copied_key {
                environment.push((name.clone(), Value::String(String::new())));
            }
            environment.push((bound.clone(), Value::Int(entry.bound)));
        }
        Some(())
    }
}

impl Evaluator<'_> {
    /// Run the update that starts at `index` and give the statement after it.
    /// `None` leaves everything to the source; `untested` then holds what the
    /// source has to leave, if this place was not compared yet.
    pub(super) fn update_map(
        &mut self,
        statements: &[Statement],
        tail: &ResolvedExpr,
        index: usize,
        untested: &mut Option<Expected>,
        environment: &mut Environment,
    ) -> Option<usize> {
        if untested.is_some() || environment.control.is_some() || self.is_watched() {
            return None;
        }
        let address = &statements[index] as *const Statement as usize;
        let declarations = self.declarations;
        let site = self.map_updates.entry(address).or_insert_with(|| {
            recognise(declarations, statements, tail, index)
                .map_or(Site::Source, |update| Site::Untested(Arc::new(update)))
        });
        match site.clone() {
            Site::Source => None,
            Site::Untested(update) => {
                let key = update.key(environment)?.to_owned();
                let entry = update.entry(environment, &key)?;
                let entries = update.map(environment)?.len() + usize::from(entry.position.is_err());
                *untested = Some(Expected {
                    site: address,
                    key,
                    bound: entry.bound,
                    value: entry.value,
                    entries,
                    steps: self.steps.checked_add(update.steps)?,
                    update,
                });
                None
            }
            Site::Agrees(update) => {
                if self.budget.checked_sub(self.steps)? < update.steps {
                    return None;
                }
                update.run(environment)?;
                self.steps += update.steps;
                #[cfg(test)]
                tests::TAKEN.with(|taken| taken.set(taken.get() + 1));
                Some(update.next)
            }
        }
    }

    /// Compare a completed source with the operation once `next` is past it.
    pub(super) fn settle_map_update(
        &mut self,
        untested: &mut Option<Expected>,
        next: usize,
        environment: &Environment,
    ) {
        let Some(expected) = untested.take_if(|expected| expected.update.next <= next) else {
            return;
        };
        let update = &expected.update;
        let entry = update.map(environment).and_then(|map| {
            let held = map.held(map.position(&expected.key).ok()?)?;
            Some((held, map.len()))
        });
        let bound = match &update.change {
            Change::Read { bound, .. } => {
                matches!(environment.get(bound), Some(Value::Int(value)) if *value == expected.bound)
            }
            _ => true,
        };
        let agrees = bound
            && self.steps == expected.steps
            && entry == Some((expected.value, expected.entries));
        self.map_updates.insert(
            expected.site,
            if agrees {
                Site::Agrees(expected.update)
            } else {
                Site::Source
            },
        );
    }
}

#[cfg(test)]
mod tests;
