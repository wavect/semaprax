//! Compatibility facade for source-level semantic verification.
//!
//! New compiler stages should consume [`crate::hir`] so resolved identities and
//! validated types remain the shared semantic boundary. This module stays
//! public for callers that need the established parsed-source diagnostics.

use crate::ast::Program;
use crate::diagnostic::Diagnostic;

/// Verify parsed source while preserving the established diagnostic contract.
pub fn verify(program: &Program) -> Vec<Diagnostic> {
    let mut diagnostics = crate::source_verify::verify(program);
    // Reports and editors stop here without resolving, so the one refusal that
    // needs the class of a receiver joins the source diagnostics.
    let mut errors = diagnostics.iter().filter(|item| item.severity.is_error());
    let library = match (errors.next(), errors.next()) {
        (None, _) => false,
        (Some(only), None) if only.code == "SPX-T105" => true,
        _ => return without_main_warning(program, diagnostics),
    };
    diagnostics.extend(crate::hir::loop_method_refusal(program, library));
    without_main_warning(program, diagnostics)
}

/// [`crate::hir::analyze`] with the diagnostics of [`verify`].
pub fn analyze(program: &Program) -> crate::hir::Analysis {
    let mut analysis = crate::hir::analyze(program);
    analysis.diagnostics = without_main_warning(program, analysis.diagnostics);
    analysis
}

/// `"odd {n}"` outside a template prints its braces. Where `n` is a name of
/// the function, the author most likely meant its value: a warning, since the
/// text is a valid one.
fn braced_names(program: &Program) -> impl Iterator<Item = Diagnostic> + '_ {
    crate::parser::braced_names(program)
        .into_iter()
        .map(move |(span, name)| {
            Diagnostic::warning(
                "SPX-S115",
                format!("this text prints `{{{name}}}` as written, not the value of `{name}`"),
                span,
            )
            .at_path(program.path.clone())
            .with_help(format!(
                "a text takes values only in a template: write `f\"… {{{name}}} …\"` \
                 for the value of `{name}`, or `string_format(\"… {{{{{name}}}}} …\")` to keep the \
                 braces and end this warning"
            ))
        })
}

/// The warning for a missing `@id` says that a rename changes the identity.
/// The entry function must be named `main`, so it does not apply there.
fn without_main_warning(program: &Program, mut found: Vec<Diagnostic>) -> Vec<Diagnostic> {
    found.extend(braced_names(program));
    let main = program
        .functions
        .iter()
        .find(|function| function.name == "main" && !function.explicit_id);
    if let Some(main) = main {
        found.retain(|item| item.code != "SPX-S103" || item.span != Some(main.name_span));
    }
    found
        .into_iter()
        .map(|item| with_earlier_use(program, item))
        .collect()
}

/// `SPX-O101` with the use of the name before the refused one: the statement
/// that took the value, where the function has one before it (#3036).
fn with_earlier_use(program: &Program, item: Diagnostic) -> Diagnostic {
    let name = item
        .message
        .strip_prefix("use of resource `")
        .and_then(|rest| rest.strip_suffix("` after ownership was moved"));
    let (Some(name), Some(refused), "SPX-O101") = (name, item.span, item.code) else {
        return item;
    };
    let function = program
        .functions
        .iter()
        .find(|function| function.span.start <= refused.start && refused.end <= function.span.end);
    let mut earlier: Option<crate::ast::Span> = None;
    if let Some(function) = function {
        function.body.visit_all_nodes(&mut |expression| {
            let named = matches!(&expression.kind, crate::ast::ExprKind::Var(used) if used == name);
            let before = expression.span.start < refused.start;
            if named && before && earlier.is_none_or(|found| found.start < expression.span.start) {
                earlier = Some(expression.span);
            }
        });
    }
    let Some(span) = earlier else {
        return item;
    };
    let label = format!("`{name}` was last used here, before this use");
    let location = crate::diagnostic::RelatedLocation {
        path: None,
        span,
        label,
        owner: None,
    };
    let why = function.and_then(|function| why_taken(program, function, name, span));
    let item = item.with_related(location);
    match why {
        Some(why) => {
            let help = match &item.help {
                Some(help) => format!("{help}; {why}"),
                None => why,
            };
            item.with_help(help)
        }
        None => item,
    }
}

/// Why the call that took `name` at `span` has an `own` parameter there: the
/// place in the callee that gives the value away, which is also what decides a
/// mode that is not written.
fn why_taken(
    program: &Program,
    function: &crate::ast::Function,
    name: &str,
    span: crate::ast::Span,
) -> Option<String> {
    let mut call = None;
    function.body.visit_all_nodes(&mut |expression| {
        if let crate::ast::ExprKind::Call {
            name: callee, args, ..
        } = &expression.kind
        {
            let taken = args.iter().position(|argument| {
                argument.span == span
                    && matches!(&argument.kind, crate::ast::ExprKind::Var(used) if used == name)
            });
            if let Some(index) = taken {
                call = Some((callee.clone(), index));
            }
        }
    });
    let (callee, index) = call?;
    let (place, how) = crate::parser::param_modes::given_away(program, &callee, index)?;
    let target = program.functions.iter().find(|item| item.name == callee)?;
    let param = &target.params.get(index)?.name;
    Some(format!(
        "`{callee}` takes `{param}` as `own` because line {}, column {} {how}; a mode that is \
         not written is chosen from the body",
        place.line, place.column
    ))
}
