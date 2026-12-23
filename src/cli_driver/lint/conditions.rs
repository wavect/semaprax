//! SPX-LINT016: an `if` or `while` condition with only one possible value.
use super::values::decided;
use super::{checked_functions, Advice, CheckedModule, Program, Rule};
use semaprax::hir::{self, ResolvedExpr, ResolvedExprKind as E, ResolvedStatement};

pub(super) fn collect(program: &Program, checked: &CheckedModule<'_>, found: &mut Vec<Advice>) {
    let mut judge = |condition: &ResolvedExpr, repeats: bool| {
        // A literal is written on purpose, as in `while true` and `loop`.
        if matches!(condition.kind, E::Bool(_)) {
            return;
        }
        let Some(value) = decided(condition) else {
            return;
        };
        let effect = match (repeats, value) {
            (false, true) => "so the other branch never runs",
            (false, false) => "so its branch never runs",
            (true, true) => "so it never ends the loop",
            (true, false) => "so the loop never runs",
        };
        found.push(Advice {
            rule: Rule::Condition,
            span: condition.span,
            subject: value.to_string(),
            message: format!("this condition is always {value}, {effect}"),
            help: "compare with the intended value, or remove the condition".into(),
        });
    };
    for (_, checked) in checked_functions(program, checked) {
        hir::function_value::walk(checked, |expr| match &expr.kind {
            E::If { condition, .. } => judge(condition, false),
            E::Block { statements, .. } => {
                for statement in statements {
                    if let ResolvedStatement::While { condition, .. }
                    | ResolvedStatement::LexicalWhile { condition, .. } = statement
                    {
                        judge(condition, true);
                    }
                }
            }
            _ => {}
        });
    }
}
