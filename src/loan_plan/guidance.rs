//! Recovery context for the unchanged per-function checked-work refusal.

use crate::{
    diagnostic::Diagnostic,
    hir::{ResolvedExpr, ResolvedFunction, ResolvedProgram},
};

/// Place a planner refusal of checked source at the argument that has no owner
/// to borrow from, or else at the function it was planning.
pub(crate) fn place_refusal(
    program: &ResolvedProgram,
    function: &ResolvedFunction,
    mut refusal: Diagnostic,
) -> Diagnostic {
    if refusal.message == "borrowed call lacks an exact place origin" {
        if let Some(argument) = unplaced_argument(program, function) {
            refusal = refusal.refused_at(argument.span);
        }
        if refusal.help.is_none() {
            refusal = refusal.with_help(
                "a borrowed argument must be a name, a field path or a view of one: bind the value with `let` and pass the name",
            );
        }
    }
    if refusal.message == "function exceeds 256 shared loans" && refusal.help.is_none() {
        refusal = refusal.with_help(
            "every borrowed call and view in one function counts; move part of the body into a helper function that takes the borrowed values",
        );
    }
    refusal.refused_at(function.body.span)
}

fn unplaced_argument<'a>(
    program: &ResolvedProgram,
    function: &'a ResolvedFunction,
) -> Option<&'a ResolvedExpr> {
    let mut pending = vec![&function.body];
    while let Some(expression) = pending.pop() {
        for (_, argument) in super::borrowed_call_arguments(program, expression) {
            if super::expression_place(argument).is_none() {
                return Some(argument);
            }
        }
        super::push_children(expression, &mut pending);
    }
    None
}

pub(super) fn work_limit(mut diagnostic: Diagnostic, function: &ResolvedFunction) -> Diagnostic {
    if diagnostic.code != "SPX-H006"
        || diagnostic.message != "loan analysis exceeds 1,000,000 checked work"
    {
        return diagnostic;
    }
    let span = function.body.span;
    if diagnostic.span.is_none() && span.start < span.end && span.line > 0 && span.column > 0 {
        diagnostic.span = Some(span);
    }
    if diagnostic.help.is_none() {
        diagnostic.help = Some(format!(
            "function @id({:?}) reached the per-function loan-analysis limit; split large functions into smaller helpers and keep borrowed views local to their last use; the work limit remains 1,000,000",
            function.id.as_str()
        ));
    }
    diagnostic
}

/// The help of an overlap: where the loan begins and, when the loan begins
/// later in the statement that replaces its owner, as in `text = f(text);`
/// with a function that borrows its argument, the two statements to write.
pub(super) fn overlap(operation: crate::ast::Span, loan: crate::ast::Span) -> String {
    let mut help = format!(
        "the active shared loan begins at {}:{}; end its uses before moving, mutating, or transferring the owner",
        loan.line, loan.column
    );
    if operation.line == loan.line && operation.start < loan.start {
        help.push_str(
            ": a call that borrows a name cannot be assigned to that name in the same \
             statement, so write `let next = f(name);` and then `name = next;`",
        );
    }
    help
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> crate::hir::ResolvedProgram {
        let source = include_str!("../../tests/language/while_loops/record_borrow_renewal.spx");
        let ast = crate::check(source, std::path::Path::new("loan-limit-context.spx")).unwrap();
        crate::hir::resolve(&ast).unwrap()
    }

    #[test]
    fn loan_work_limit_identifies_the_function_without_changing_the_guard() {
        let program = fixture();
        let function = program
            .functions
            .iter()
            .find(|f| f.id.as_str() == "matcher.run")
            .unwrap();
        let mut work = crate::loan_plan::WorkCounter::new(0);
        let selected =
            crate::loan_plan::build_cfg_plan_counted(&program, function, &mut work).unwrap_err();
        assert_eq!(work.used, 1);
        let diagnostic = work_limit(selected, function);
        assert_eq!(diagnostic.code, "SPX-H006");
        assert_eq!(
            diagnostic.message,
            "loan analysis exceeds 1,000,000 checked work"
        );
        assert_eq!(diagnostic.span, Some(function.body.span));
        assert_eq!(diagnostic.path, None);
        let help = diagnostic.help.unwrap();
        assert!(help.contains("function @id(\"matcher.run\")"));
        assert!(help.contains("smaller helpers"));
        assert!(help.contains("work limit remains 1,000,000"));
    }

    #[test]
    fn an_overlap_in_the_assigning_statement_names_the_two_statements() {
        let at = |start: usize, column: usize| crate::ast::Span {
            start,
            end: start + 4,
            line: 3,
            column,
        };
        // `text = f(text);`: the assignment starts before the loan it ends.
        let same = super::overlap(at(40, 5), at(49, 14));
        assert!(same.starts_with("the active shared loan begins at 3:14;"));
        assert!(same.contains("`let next = f(name);` and then `name = next;`"));
        let earlier = super::overlap(at(49, 14), at(40, 5));
        assert!(earlier.ends_with("transferring the owner"), "{earlier}");
    }

    #[test]
    fn loan_work_limit_preserves_selected_blame_and_missing_provenance() {
        let program = fixture();
        let function = &program.functions[0];
        let selected = Diagnostic::error(
            "SPX-H006",
            "move, mutation, or transfer overlaps an active shared loan",
            function.body.span,
        )
        .at_path("held.spx")
        .with_help("the active shared loan begins at 2:3");
        let diagnostic = work_limit(selected.clone(), function);
        assert_eq!(diagnostic.code, selected.code);
        assert_eq!(diagnostic.message, selected.message);
        assert_eq!(diagnostic.path, selected.path);
        assert_eq!(diagnostic.span, selected.span);
        assert_eq!(diagnostic.help, selected.help);
        let mut synthetic = function.clone();
        synthetic.body.span = crate::ast::Span::default();
        let selected = Diagnostic::io("SPX-H006", "loan analysis exceeds 1,000,000 checked work");
        let diagnostic = work_limit(selected, &synthetic);
        assert_eq!(diagnostic.span, None);
        assert_eq!(diagnostic.path, None);
    }
}
