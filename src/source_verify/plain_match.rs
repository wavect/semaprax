//! `SPX-O111` for a plain `match` over a variant that owns something.
//!
//! The parser spells such a `match` as `match own` where this file declares the
//! scrutinee (`parser/owned_match.rs`). What is left is a borrowed value, a
//! result whose type another module declares, or a guarded arm. The help writes
//! the whole header and every arm pattern, because `match own` and `match
//! borrow` have one arm for each case and no `_`.

use crate::ast::program_source::ProgramSource;
use crate::ast::{
    Expr, MatchArm, MatchPattern, MatchPatternField, ParamMode, VariantCaseDeclaration,
};
use crate::diagnostic::Diagnostic;
use crate::source_verify::diagnostics::error;

/// A longer scrutinee or arm list is not repeated in the help.
const MAX_SHOWN: usize = 240;

pub(super) fn refusal(
    program: &dyn ProgramSource,
    scrutinee: &Expr,
    mode: ParamMode,
    cases: Option<&[VariantCaseDeclaration]>,
    arms: &[MatchArm],
) -> Diagnostic {
    let (word, does) = match mode {
        ParamMode::Borrow | ParamMode::Shared => ("borrow", "reads the value in place"),
        ParamMode::Own | ParamMode::Value => ("own", "consumes the value"),
    };
    let rewrite = rewrite(word, scrutinee, cases.unwrap_or_default(), arms)
        .filter(|rewrite| rewrite.len() <= MAX_SHOWN)
        .unwrap_or_else(|| format!("match {word} ... {{ ... }}"));
    let mut help = format!(
        "write `{rewrite}`: `match {word}` {does} and has one arm for each case, without `_`"
    );
    if arms.iter().any(|arm| arm.guard.is_some()) {
        help.push_str("; its arms take no guard, so test inside the arm with `if`");
    }
    error(
        program,
        "SPX-O111",
        "plain variant match requires a Copy scrutinee",
        scrutinee.span,
    )
    .with_help(help)
}

/// The accepted `match`, with `...` for the arm values. `None` when an arm has
/// a pattern that names no case.
fn rewrite(
    word: &str,
    scrutinee: &Expr,
    cases: &[VariantCaseDeclaration],
    arms: &[MatchArm],
) -> Option<String> {
    let mut owner = None;
    let mut bound: Vec<(&str, &[MatchPatternField])> = Vec::new();
    for arm in arms {
        match &arm.pattern {
            MatchPattern::Variant {
                type_name,
                case_name,
                fields,
                ..
            } => {
                owner = Some(type_name.as_str());
                bound.push((case_name.as_str(), fields.as_slice()));
            }
            MatchPattern::Wildcard { .. } => {}
            _ => return None,
        }
    }
    let owner = owner?;
    let short = matches!(owner, "Option" | "Result");
    let mut text = format!("match {word} {} {{ ", crate::format::expr(scrutinee, 0));
    for case in cases {
        let named = bound
            .iter()
            .find(|(name, _)| *name == case.name)
            .map(|(_, fields)| *fields)
            .unwrap_or_default();
        let bindings: Vec<_> = case
            .fields
            .iter()
            .map(|field| match named.iter().find(|n| n.name == field.name) {
                Some(named) => (field, named.binding.clone()),
                None => (field, format!("_{}", field.name)),
            })
            .collect();
        match (short, bindings.as_slice()) {
            (true, []) => text.push_str(&case.name),
            (true, [(_, name)]) => text.push_str(&format!("{}({name})", case.name)),
            _ => {
                let fields: Vec<_> = bindings
                    .iter()
                    .map(|(field, name)| format!("{}: {name}", field.name))
                    .collect();
                let fields = match fields.is_empty() {
                    true => "{}".to_owned(),
                    false => format!("{{ {} }}", fields.join(", ")),
                };
                text.push_str(&format!("{owner}::{} {fields}", case.name));
            }
        }
        text.push_str(" => ..., ");
    }
    text.push('}');
    Some(text)
}
