//! The numbers of the names that no text shows: `if x { … }` as a statement is
//! a `let _if7 = …;` whose name `fmt` leaves out.
//!
//! A rewrite may take a number and not use it. The printed text has no trace of
//! that, so the file and its canonical text would number these names apart. They
//! take the lowest numbers that no printed name has, in the order they had. A
//! file without a gap keeps every number, and a printed name always does.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    Expr, ExprKind, Function, LetSyntax, MatchPattern, Program, RecordMatchFieldPattern,
    RecordMatchPatternField, Statement, TypeDeclarationKind,
};

use super::each_child;

/// Called with each name, and whether the text of the file leaves it out.
type See<'s> = &'s mut dyn FnMut(&mut String, bool);

pub(super) fn settle(program: &mut Program) {
    let mut hidden = BTreeSet::new();
    let mut shown = BTreeSet::new();
    in_program(program, &mut |name, left_out| {
        if let Some(number) = number(name) {
            if left_out {
                hidden.insert(number);
            } else {
                shown.insert(number);
            }
        }
    });
    // A name that is left out may be read, as the counter of a range is.
    let mut numbers = BTreeMap::new();
    let mut next = 0usize;
    for &old in &hidden {
        next += 1;
        while shown.contains(&next) && !hidden.contains(&next) {
            next += 1;
        }
        if next != old {
            numbers.insert(old, next);
        }
    }
    if numbers.is_empty() {
        return;
    }
    in_program(program, &mut |name, _| {
        if let Some(new) = number(name).and_then(|number| numbers.get(&number)) {
            *name = format!("_if{new}");
        }
    });
}

/// Give every name of `names` its new one, wherever it is bound or read.
pub(super) fn rename(program: &mut Program, names: &BTreeMap<String, String>) {
    in_program(program, &mut |name, _| {
        if let Some(new) = names.get(name.as_str()) {
            *name = new.clone();
        }
    });
}

/// Whether the parser made this name.
pub(super) fn made(name: &str) -> bool {
    number(name).is_some()
}

/// The number of a name that the parser made.
fn number(name: &str) -> Option<usize> {
    let digits = name.strip_prefix("_if")?;
    let number = digits.parse().ok()?;
    (format!("{number}") == digits).then_some(number)
}

fn in_program(program: &mut Program, see: See<'_>) {
    for function in &mut program.functions {
        in_function(function, see);
    }
    for declaration in &mut program.types {
        if let TypeDeclarationKind::Class { methods, .. } = &mut declaration.kind {
            for method in methods {
                in_function(method, see);
            }
        }
    }
}

fn in_function(function: &mut Function, see: See<'_>) {
    for param in &mut function.params {
        see(&mut param.name, false);
    }
    for clause in function.requires.iter_mut().chain(&mut function.ensures) {
        in_value(clause, see);
    }
    in_value(&mut function.body, see);
}

fn in_value(value: &mut Expr, see: See<'_>) {
    match &mut value.kind {
        ExprKind::Var(name) | ExprKind::Call { name, .. } => see(name, false),
        ExprKind::Closure { params, .. } => {
            for param in params {
                see(&mut param.name, false);
            }
        }
        ExprKind::Match { arms, .. } => {
            for arm in arms {
                match &mut arm.pattern {
                    MatchPattern::Variant { fields, .. } => {
                        for field in fields {
                            see(&mut field.binding, false);
                        }
                    }
                    MatchPattern::Record { fields, .. } => in_record(fields, see),
                    MatchPattern::Binding { name, .. } => see(name, false),
                    _ => {}
                }
            }
        }
        ExprKind::Block { statements, .. } => {
            for statement in statements {
                in_statement(statement, see);
            }
        }
        _ => {}
    }
    each_child(value, &mut |child| in_value(child, see));
}

fn in_record(fields: &mut [RecordMatchPatternField], see: See<'_>) {
    for field in fields {
        match &mut field.pattern {
            RecordMatchFieldPattern::Binding { name, .. } => see(name, false),
            RecordMatchFieldPattern::Record { fields, .. } => in_record(fields, see),
            RecordMatchFieldPattern::Wildcard { .. } => {}
        }
    }
}

fn in_statement(statement: &mut Statement, see: See<'_>) {
    match statement {
        Statement::Let { name, syntax, .. } => {
            let left_out = match syntax {
                LetSyntax::Authored
                | LetSyntax::Decreases
                | LetSyntax::ScopedPair(_)
                | LetSyntax::Task => false,
                LetSyntax::Audited(call) => call.discarded,
                LetSyntax::StatementIf(_)
                | LetSyntax::BranchTail
                | LetSyntax::ExpressionStatement
                | LetSyntax::RangeFor
                | LetSyntax::InvariantEntry
                | LetSyntax::InvariantPass => true,
            };
            see(name, left_out);
        }
        Statement::Assign { name, .. } => see(name, false),
        Statement::For { item, .. } | Statement::ForOwn { item, .. } => see(item, false),
        Statement::ForBorrow { item, index, .. } => {
            see(item, false);
            if let Some(index) = index {
                see(&mut index.name, false);
            }
        }
        Statement::Unsafe { .. } | Statement::While { .. } => {}
    }
}
