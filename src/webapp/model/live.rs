//! The opt-in change feed of one entity. The bound is part of the source, so
//! an undeclared entity never enters a stream.
use super::{shape_error, Function, Translator};
use crate::ast::ExprKind;
use crate::diagnostic::Diagnostic;

pub(super) const HELP: &str = "use a pure zero-argument <entity>_live returning a direct <RecordName>Live literal with one field, events: i64, from 1 to 1024 retained changes";

const MAX_EVENTS: i64 = 1024;

/// The declared number of retained changes.
pub(super) fn events(function: &Function) -> Result<u32, Vec<Diagnostic>> {
    let invalid = |reason: &str| {
        vec![shape_error(
            format!("invalid live `{}`: {reason}", function.name),
            function.name_span,
            HELP,
        )]
    };
    if !function.params.is_empty() {
        return Err(invalid("expected no parameters"));
    }
    let [field] = Translator::constructor(function, "live")? else {
        return Err(invalid("expected only `events`"));
    };
    match field.value.kind {
        ExprKind::Int(events) if (1..=MAX_EVENTS).contains(&events) => Ok(events as u32),
        ExprKind::Int(_) => Err(invalid("events must be from 1 to 1024")),
        _ => Err(invalid("events must be an i64 literal")),
    }
}
