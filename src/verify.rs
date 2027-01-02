//! Compatibility facade for source-level semantic verification.
//!
//! New compiler stages should consume [`crate::hir`] so resolved identities and
//! validated types remain the shared semantic boundary. This module stays
//! public for callers that need the established parsed-source diagnostics.

use crate::ast::Program;
use crate::diagnostic::Diagnostic;

mod handoff;
mod transfers;
pub use handoff::VerifiedSource;

/// Verify parsed source while preserving the established diagnostic contract.
pub fn verify(program: &Program) -> Vec<Diagnostic> {
    inspect(program).0
}

/// The one source pass that [`verify`] and [`crate::hir::analyze`] share.
pub(crate) fn source_pass(program: &Program) -> Vec<Diagnostic> {
    #[cfg(test)]
    handoff::count_source_pass();
    crate::source_verify::verify(program)
}

/// The diagnostics of [`verify`], and whether they describe a lowered copy of
/// `program` instead of `program` itself.
fn inspect(program: &Program) -> (Vec<Diagnostic>, bool) {
    if crate::inline_views::present(program) {
        // The handoff retains the authored program. Never give it the
        // directly-verified status of the private executable projection.
        return (analyze(program).diagnostics, true);
    }
    match crate::parser::protocol_bounds::lower(program) {
        Ok(Some(lowered)) => (verify_lowered(&lowered), true),
        Ok(None) => (verify_lowered(program), false),
        Err(error) => (vec![error], true),
    }
}

fn verify_lowered(program: &Program) -> Vec<Diagnostic> {
    let mut diagnostics = source_pass(program);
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
    let mut transfer_budget = 32usize;
    found
        .into_iter()
        .map(|item| {
            let explain = transfer_budget > 0
                && matches!(item.code, "SPX-O101" | "SPX-O107" | "SPX-O109" | "SPX-O110");
            if explain {
                transfer_budget -= 1;
            }
            with_earlier_use(program, item, explain)
        })
        .collect()
}

/// A refused use of a moved place with the transfers that took it (#3986). An
/// `SPX-O101` without a proven transfer names the use before it (#3036).
fn with_earlier_use(program: &Program, mut item: Diagnostic, explain: bool) -> Diagnostic {
    let (Some(refused), "SPX-O101" | "SPX-O107" | "SPX-O109" | "SPX-O110") = (item.span, item.code)
    else {
        return item;
    };
    let function = program
        .functions
        .iter()
        .find(|function| function.span.start <= refused.start && refused.end <= function.span.end);
    let moved = function
        .filter(|_| explain)
        .map_or_else(Vec::new, |function| {
            transfers::before(program, function, &item)
        });
    let mut earlier = moved.first().map(|transfer| transfer.span);
    let proven = earlier.is_some();
    for transfer in moved {
        item = item.with_related(crate::diagnostic::RelatedLocation {
            path: None,
            span: transfer.span,
            label: transfer.label,
            owner: None,
        });
    }
    let name = item
        .message
        .strip_prefix("use of resource `")
        .and_then(|rest| rest.strip_suffix("` after ownership was moved"))
        .map(str::to_owned);
    let (Some(name), "SPX-O101") = (name.as_deref(), item.code) else {
        return item;
    };
    if let Some(function) = function.filter(|_| !proven) {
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
    let why = function.and_then(|function| why_taken(program, function, name, span));
    if !proven {
        item = item.with_related(crate::diagnostic::RelatedLocation {
            path: None,
            span,
            label: format!("`{name}` was last used here, before this use"),
            owner: None,
        });
    }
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
    let back = given_back(target, index).unwrap_or_default();
    Some(format!(
        "`{callee}` takes `{param}` as `own` because line {}, column {} {how}; a mode that is \
         not written is chosen from the body{back}",
        place.line, place.column
    ))
}

/// How the function `target` gives back a parameter that its body changes, and
/// what the caller writes (#3068).
fn given_back(target: &crate::ast::Function, index: usize) -> Option<String> {
    use crate::ast::{ExprKind, Statement, Type};
    let param = target.params.get(index)?;
    let ExprKind::Block { statements, tail } = &target.body.kind else {
        return None;
    };
    // A changed parameter is moved to a name that changes (`parser/inferred`), a
    // changed record to one for its fields (`parser/field_changes`).
    let taken = |statement: &Statement| match statement {
        Statement::Let { name, value, .. } if matches!(&value.kind, ExprKind::Var(from) if *from == param.name) => {
            Some(name.clone())
        }
        _ => None,
    };
    let owner = statements.iter().find_map(taken)?;
    let changes = statements.iter().any(|statement| match statement {
        Statement::Let {
            name,
            mutable: true,
            value,
            ..
        } => {
            *name == owner
                || matches!(&value.kind, ExprKind::Project { base, .. }
                    if matches!(&base.kind, ExprKind::Var(from) if *from == owner))
        }
        _ => false,
    });
    if !changes {
        return None;
    }
    let (callee, name, ty) = (&target.name, &param.name, &param.ty);
    let silent = matches!(tail.kind, ExprKind::Int(0)) && tail.span.start == tail.span.end;
    let changed = if silent || target.return_type == *ty {
        // A map has no assignment as a whole.
        match ty {
            Type::Named { name: map, .. } if map == "Map" => {
                format!("let mut next = {callee}(…, {name}, …);")
            }
            _ => format!("{name} = {callee}(…, {name}, …);"),
        }
    } else {
        format!("let (value, next) = {callee}(…, {name}, …);")
    };
    Some(if target.return_type == *ty {
        format!("; `{callee}` changes `{name}` and returns it: `{changed}`")
    } else if silent {
        format!(
            "; `{callee}` changes `{name}`: to use it afterwards, return it, `fn {callee}(…, \
             {name}: {ty}, …) -> {ty} {{ …; {name} }}`, and write `{changed}`"
        )
    } else {
        format!(
            "; `{callee}` changes `{name}`: to use it afterwards, return it too, `fn \
             {callee}(…, {name}: {ty}, …) -> ({}, {ty}) {{ …; (value, {name}) }}`, and write \
             `{changed}`",
            target.return_type
        )
    })
}
