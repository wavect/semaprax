//! Explain why an effectful named declaration cannot be a scalar callback.
use super::super::function_map::FunctionMap;
use super::super::scope::{VerifierCallTarget, VerifierFrame};
use crate::ast::Type;
use crate::diagnostic::{related::RelatedLocation, Diagnostic};

pub(super) fn explain(
    frame: Option<&VerifierFrame<'_>>,
    functions: &FunctionMap<'_>,
    name: &str,
    diagnostic: Diagnostic,
) -> Diagnostic {
    let mut diagnostic = crate::source_verify::hints::with_optional_help(
        diagnostic,
        crate::source_verify::hints::variant_shorthand_help(name).map(str::to_owned),
    );
    let Some(function) = functions
        .get(name)
        .map(|f| f.payload())
        .filter(|function| !function.effects.is_empty())
    else {
        return diagnostic;
    };
    let Some(VerifierFrame::ResumeCallArgument {
        index,
        name: callee,
        target: VerifierCallTarget::Ordinary(signature),
        ..
    }) = frame
    else {
        return diagnostic;
    };
    // Omitted arguments may have failed inference precisely because an
    // effectful declaration supplies no evidence. Show the declared template
    // in that case, without inventing a substitution or granting authority.
    let parameter = match signature {
        Some(signature) => signature.params().get(*index),
        None => functions
            .get(callee)
            .and_then(|f| f.payload().params.get(*index)),
    };
    let Some(expected @ Type::Function { .. }) = parameter.map(|p| &p.ty) else {
        return diagnostic;
    };
    diagnostic.message =
        format!("effectful function `{name}` cannot serve as a pure callback").into();
    diagnostic
        .with_help(format!(
            "`{}` declares effects {{ {} }}. The expected callback {} must be pure",
            function.name,
            function.effects.join(", "),
            expected
        ))
        .with_related(RelatedLocation::declared(
            &function.name,
            function.name_span,
        ))
}
