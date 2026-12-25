//! `invariant <bool>` after the condition of a `while` or after `loop`.
//!
//! ```text
//! while i < n            let _if1: i64 = loop_invariant_1_entry(s >= 0);
//!     invariant s >= 0   while { let _if2: i64 = loop_invariant_1_pass(s >= 0); i < n } {
//! { … }                      …
//!                        }
//! ```
//!
//! The parser adds one function per clause and step whose `requires` is the
//! clause, so checking and every engine treat a false invariant as a false
//! contract. A `while true` has its checks at the head of the body, so that it
//! stays a loop without an end. Source printing, reports and failures read
//! the clause back with this module.
use super::{Expr, ExprKind, Function, LetSyntax, Program, Statement, TypeDeclarationKind};

/// No source may write an identity that begins like this (`SPX-P103`).
pub(crate) const PREFIX: &str = "loop:";
const ENTRY: &str = "entry";
const PASS: &str = "pass";

/// When a check runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Step {
    /// Before the loop.
    Entry,
    /// After a pass, also one that `continue` ended.
    Pass,
}

impl Step {
    pub const fn text(self) -> &'static str {
        match self {
            Self::Entry => "at entry",
            Self::Pass => "after a pass",
        }
    }

    pub(crate) const fn suffix(self) -> &'static str {
        match self {
            Self::Entry => ENTRY,
            Self::Pass => PASS,
        }
    }
}

/// What the identity of a check says.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Check<'a> {
    /// The function that has the loop.
    pub function: &'a str,
    pub step: Step,
}

/// The identity of the check of clause `number` of the file.
pub(crate) fn identity(function: &str, number: usize, step: Step) -> String {
    format!("{PREFIX}{function}#{number}.{}", step.suffix())
}

/// The check with the identity `id`, or nothing for any other function.
pub fn check(id: &str) -> Option<Check<'_>> {
    let (function, place) = id.strip_prefix(PREFIX)?.rsplit_once('#')?;
    let (number, step) = place.split_once('.')?;
    number.parse::<usize>().ok()?;
    let step = match step {
        ENTRY => Step::Entry,
        PASS => Step::Pass,
        _ => return None,
    };
    Some(Check { function, step })
}

/// Whether the parser added `function` for a clause.
pub fn is_check(function: &Function) -> bool {
    check(&function.stable_id).is_some()
}

/// Whether `statement` is a check, which no text spells as a statement.
pub fn is_minted(statement: &Statement) -> bool {
    matches!(
        statement,
        Statement::Let {
            syntax: LetSyntax::InvariantEntry | LetSyntax::InvariantPass,
            ..
        }
    )
}

/// The clause that a check after a pass takes.
fn passed(statement: &Statement) -> Option<&Expr> {
    match statement {
        Statement::Let {
            syntax: LetSyntax::InvariantPass,
            value,
            ..
        } => match &value.kind {
            ExprKind::Call { args, .. } => args.first(),
            _ => None,
        },
        _ => None,
    }
}

/// The clauses of a `while` and the condition as written.
pub fn of_loop<'a>(condition: &'a Expr, body: &'a Expr) -> (Vec<&'a Expr>, &'a Expr) {
    if let ExprKind::Block { statements, tail } = &condition.kind {
        let clauses: Vec<_> = statements.iter().filter_map(passed).collect();
        if !clauses.is_empty() {
            let written = if statements.iter().all(is_minted) {
                &**tail
            } else {
                condition
            };
            return (clauses, written);
        }
    }
    let clauses = match &body.kind {
        ExprKind::Block { statements, .. } => {
            let (_, statements) = super::measure::split(statements);
            statements.iter().map_while(passed).collect()
        }
        _ => Vec::new(),
    };
    (clauses, condition)
}

/// Every check of `program` with the clause that its one call takes.
pub fn clauses(program: &Program) -> Vec<(&Function, &Expr)> {
    let checks: Vec<_> = (program.functions.iter())
        .filter(|function| is_check(function))
        .collect();
    if checks.is_empty() {
        return Vec::new();
    }
    let methods = (program.types.iter())
        .filter_map(|declaration| match &declaration.kind {
            TypeDeclarationKind::Class { methods, .. } => Some(methods),
            _ => None,
        })
        .flatten();
    let mut found = Vec::with_capacity(checks.len());
    for function in program.functions.iter().chain(methods) {
        collect(&function.body, &checks, &mut found);
    }
    found
}

fn collect<'a>(root: &'a Expr, checks: &[&'a Function], found: &mut Vec<(&'a Function, &'a Expr)>) {
    let mut open = vec![root];
    while let Some(value) = open.pop() {
        if let ExprKind::Call { name, args, .. } = &value.kind {
            let called = checks.iter().find(|check| check.name == *name);
            if let (Some(check), Some(clause)) = (called, args.first()) {
                found.push((*check, clause));
            }
        }
        value.for_each_child(|child| open.push(child));
    }
}

#[cfg(test)]
mod tests {
    use super::{check, identity, Step};

    #[test]
    fn an_identity_names_the_function_and_the_step() {
        let id = identity("app.sum#x", 12, Step::Pass);
        assert_eq!(id, "loop:app.sum#x#12.pass");
        let found = check(&id).unwrap();
        assert_eq!((found.function, found.step), ("app.sum#x", Step::Pass));
        for other in ["app.loop", "loop:app.f", "loop:a#b.pass"] {
            assert!(check(other).is_none(), "{other}");
        }
    }
}
