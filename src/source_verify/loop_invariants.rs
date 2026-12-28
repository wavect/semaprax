//! What a loop `invariant` may call: as in a `requires`, nothing with an
//! effect. Its type is that of the parameter of its check, and its names are
//! those of the function, so the body's own checks cover both.

use super::diagnostics::error;
use super::function_map::FunctionMap;
use crate::ast::loop_invariants::is_check;
use crate::ast::program_source::ProgramSource;
use crate::ast::{Expr, ExprKind, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;

pub(super) fn check_loop_invariants(
    program: &dyn ProgramSource,
    functions: &FunctionMap<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !functions
        .iter()
        .any(|(_, function)| is_check(function.payload()))
    {
        return;
    }
    name_the_clause(diagnostics);
    for function in program.functions() {
        check_body(
            program,
            &function.name,
            &function.body,
            functions,
            diagnostics,
        );
    }
    for declaration in program.types() {
        if let TypeDeclarationKind::Class { methods, .. } = &declaration.kind {
            for method in methods {
                check_body(program, &method.name, &method.body, functions, diagnostics);
            }
        }
    }
}

/// What the checks of the bodies said of the call of a check, in the words of
/// the source. The clause is read once at entry and once after a pass, and is
/// refused once.
fn name_the_clause(diagnostics: &mut Vec<Diagnostic>) {
    let mut seen = std::collections::BTreeSet::new();
    diagnostics.retain_mut(|diagnostic| {
        let Some(text) = in_source_words(&diagnostic.message) else {
            return true;
        };
        let start = diagnostic.span.map(|span| span.start);
        diagnostic.message = text.clone().into();
        // It would lead to a declaration that no source has.
        diagnostic.related = None;
        seen.insert((diagnostic.code, start, text))
    });
}

/// `message` without the name of a check, or nothing when it has none.
fn in_source_words(message: &str) -> Option<String> {
    let (before, rest) = message.split_once("`loop_invariant")?;
    let (name, after) = rest.split_once('`')?;
    if !name.ends_with("_entry") && !name.ends_with("_pass") {
        return None;
    }
    let before = before
        .strip_suffix("argument `invariant` to ")
        .unwrap_or(before);
    Some(format!("{before}a loop `invariant`{after}"))
}

fn check_body(
    program: &dyn ProgramSource,
    name: &str,
    body: &Expr,
    functions: &FunctionMap<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let is_step =
        |callee: &str| (functions.get(callee)).is_some_and(|function| is_check(function.payload()));
    let mut seen = std::collections::BTreeSet::new();
    body.visit_all_nodes(&mut |value| {
        let ExprKind::Call {
            name: step, args, ..
        } = &value.kind
        else {
            return;
        };
        let (true, Some(clause)) = (is_step(step), args.first()) else {
            return;
        };
        // The checks at entry and after a pass have the same clause.
        if !seen.insert(clause.span.start) {
            return;
        }
        clause.visit_calls(&mut |callee, span| {
            let effectful = match functions.get(callee) {
                Some(target) => !target.payload().effects.is_empty(),
                None => {
                    crate::host_io_ops::by_name(callee).is_some()
                        || crate::command_io_ops::by_name(callee).is_some()
                }
            };
            if effectful {
                diagnostics.push(
                    error(
                        program,
                        "SPX-C102",
                        format!("a loop invariant of `{name}` calls effectful function `{callee}`"),
                        span,
                    )
                    .with_help("contracts must be deterministic and effect-free"),
                );
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::in_source_words;

    #[test]
    fn a_message_names_the_clause() {
        let of_check =
            "argument `invariant` to `loop_invariant_1_entry` expects bool, received i64";
        let words = "a loop `invariant` expects bool, received i64";
        assert_eq!(in_source_words(of_check).as_deref(), Some(words));
        assert_eq!(in_source_words("`loop_invariant` is unknown"), None);
    }
}
