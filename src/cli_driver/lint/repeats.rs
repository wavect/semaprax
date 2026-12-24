//! SPX-LINT021: code whose work is lost or repeated: a value replaced before it
//! is read, an `if` with two equal branches, and an `else if` that repeats an
//! earlier condition of its chain.
use super::unread::Functions;
use super::{
    checked_functions, location, scalar_literal, Advice, CheckedModule, LetSyntax, Location,
    Program, Rule, Statement,
};
use semaprax::ast::{expression_statement::is_generated_name, Expr, ExprKind};
use semaprax::format::expr as text;
use semaprax::hir::{self, ResolvedExprKind};
use std::collections::BTreeSet;

pub(super) fn collect(
    program: &Program,
    checked: &CheckedModule<'_>,
    functions: &Functions<'_>,
    found: &mut Vec<Advice>,
) {
    for (function, checked) in checked_functions(program, checked) {
        let mut quiet = BTreeSet::new();
        hir::function_value::walk(checked, |expr| {
            if matches!(expr.kind, ResolvedExprKind::Call { .. }) && functions.effectless(expr) {
                quiet.insert(location(expr.span));
            }
        });
        // A closure may read a local at a later call.
        let mut closures = false;
        function.body.visit_all_nodes(&mut |expr| {
            closures |= matches!(expr.kind, ExprKind::Closure { .. });
        });
        // The later conditions of a chain that is already being read.
        let mut chained = BTreeSet::new();
        function.body.visit_all_nodes(&mut |expr| match &expr.kind {
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } if authored(expr) => {
                if same(then_branch, else_branch) {
                    found.push(advice(
                        expr.span,
                        "branches",
                        "both branches of this `if` are equal, so its condition changes nothing"
                            .into(),
                        "correct one branch, or keep the code without the `if`",
                    ));
                }
                if !chained.contains(&location(expr.span)) {
                    chain(expr, &quiet, &mut chained, found);
                }
            }
            ExprKind::Block { statements, .. } if !closures => replaced(statements, &quiet, found),
            _ => {}
        });
    }
}

fn advice(span: super::Span, subject: &str, message: String, help: &str) -> Advice {
    Advice {
        rule: Rule::Repeat,
        span,
        subject: subject.into(),
        message,
        help: help.into(),
    }
}

/// The parser also builds `if` for a `match` over text and for a map entry.
/// Only a written one starts before its condition.
fn authored(expr: &Expr) -> bool {
    matches!(&expr.kind, ExprKind::If { condition, .. }
        if expr.span.start < condition.span.start)
}

fn same(left: &Expr, right: &Expr) -> bool {
    let (
        ExprKind::Block { statements, tail },
        ExprKind::Block {
            statements: others,
            tail: other,
        },
    ) = (&left.kind, &right.kind)
    else {
        return false;
    };
    // `if ready { }` has no second branch in the source.
    let empty = statements.is_empty() && tail.span.end >= left.span.end;
    !empty
        && statements.len() == others.len()
        && std::mem::discriminant(&tail.kind) == std::mem::discriminant(&other.kind)
        && text(left, 0) == text(right, 0)
}

/// The conditions of `if … else if …`, each with those above it.
fn chain(
    first: &Expr,
    quiet: &BTreeSet<Location>,
    chained: &mut BTreeSet<Location>,
    found: &mut Vec<Advice>,
) {
    let mut above = BTreeSet::new();
    let mut next = Some(first);
    while let Some(expr) = next.take() {
        let ExprKind::If {
            condition,
            else_branch,
            ..
        } = &expr.kind
        else {
            return;
        };
        chained.insert(location(expr.span));
        if !authored(expr) || !settled(condition, quiet) {
            // The condition may change what the later ones read.
            return;
        }
        if !above.insert(text(condition, 0)) {
            found.push(advice(
                condition.span,
                "condition",
                "this condition repeats an earlier one of the chain, so its branch never runs"
                    .into(),
                "write the intended condition, or remove the branch",
            ));
        }
        if let ExprKind::Block { statements, tail } = &else_branch.kind {
            if statements.is_empty() {
                next = Some(tail);
            }
        }
    }
}

/// Evaluating the expression only yields its value or fails.
fn settled(expr: &Expr, quiet: &BTreeSet<Location>) -> bool {
    let mut settled = true;
    expr.visit_all_nodes(&mut |expr| {
        settled &= match &expr.kind {
            ExprKind::Var(_)
            | ExprKind::String(_)
            | ExprKind::Unary { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Project { .. } => true,
            ExprKind::Call { .. } => quiet.contains(&location(expr.span)),
            kind => scalar_literal(kind),
        };
    });
    settled
}

fn names(name: &str, text: &str) -> bool {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|word| word == name)
}

/// Two writes of one name in the same block without a read between them.
fn replaced(statements: &[Statement], quiet: &BTreeSet<Location>, found: &mut Vec<Advice>) {
    for (index, statement) in statements.iter().enumerate() {
        let (name, span, value) = match statement {
            // A literal in a `let` is often only a start value.
            Statement::Let {
                syntax: LetSyntax::Authored,
                mutable: true,
                name,
                name_span,
                value,
                ..
            } if !scalar_literal(&value.kind) && !matches!(value.kind, ExprKind::String(_)) => {
                (name, *name_span, value)
            }
            Statement::Assign {
                name,
                name_span,
                field: None,
                value,
                ..
            } => (name, *name_span, value),
            _ => continue,
        };
        if is_generated_name(name) || name.starts_with('_') || !settled(value, quiet) {
            continue;
        }
        for later in &statements[index + 1..] {
            let parts = || (0..2).filter_map(move |part| later.child(part));
            // `break` may lead to a read after the loop.
            let mut stays = true;
            for part in parts() {
                part.visit_all_nodes(&mut |expr| {
                    stays &= !matches!(
                        expr.kind,
                        ExprKind::LexicalExit { .. } | ExprKind::Yield { .. }
                    );
                });
            }
            if !stays || parts().any(|part| names(name, &text(part, 0))) {
                break;
            }
            match later {
                Statement::Assign {
                    name: again, field, ..
                } if again == name => {
                    if field.is_none() {
                        found.push(advice(
                            span,
                            "replaced",
                            format!("this value of `{name}` is replaced before anything reads it"),
                            "use the value, or remove this statement",
                        ));
                    }
                    break;
                }
                _ => {}
            }
        }
    }
}
