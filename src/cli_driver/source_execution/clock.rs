//! Check the clock provider before acquiring any command inputs.
use super::*;

fn pinned(program: &semaprax::ast::Program) -> bool {
    program
        .permits
        .iter()
        .any(|effect| effect == "clock.pinned")
}

fn refuse<T>(message: &str, json: bool) -> Result<T, u8> {
    report_all(&[Diagnostic::io("SPX-E164", message)], json);
    Err(2)
}

pub(super) fn unsupported(program: &semaprax::ast::Program, json: bool) -> Result<(), u8> {
    if let Some(marker) = program
        .permits
        .iter()
        .find(|effect| matches!(effect.as_str(), "fs.isolated" | "network.http.recorded"))
    {
        return refuse(&format!("this target cannot supply `{marker}`"), json);
    }
    if pinned(program) {
        return refuse(
            "this target cannot supply `clock.pinned`; use interpreter run with --fixed-clock-ms N",
            json,
        );
    }
    Ok(())
}

/// Only discharge the mode on a private execution copy after checking
/// the explicit value. Never change the checked source graph or grant a clock.
pub(super) fn select(
    program: &semaprax::ast::Program,
    fixed: Option<i64>,
    json: bool,
) -> Result<std::borrow::Cow<'_, semaprax::ast::Program>, u8> {
    use std::borrow::Cow;
    if program.permits.iter().any(|effect| effect == "fs.isolated") {
        return refuse("fs.isolated requires a hosted in-memory fixture", json);
    }
    let required = pinned(program);
    if (required || fixed.is_some()) && !program.permits.iter().any(|effect| effect == "clock.read")
    {
        return refuse("a fixed clock requires the `clock.read` permit", json);
    }
    if required && fixed.is_none() {
        return refuse("`clock.pinned` requires --fixed-clock-ms N", json);
    }
    if !required {
        return Ok(Cow::Borrowed(program));
    }
    let mut execution = program.clone();
    execution.permits.retain(|effect| effect != "clock.pinned");
    for function in &mut execution.functions {
        function.effects.retain(|effect| effect != "clock.pinned");
    }
    Ok(Cow::Owned(execution))
}
