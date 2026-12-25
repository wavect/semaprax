//! Target admission gates the aggregate lane applies before it emits anything.
//!
//! Both module profiles ask the same question first: does this program use a
//! semantic profile the WebAssembly lane does not implement? Answering it in
//! one place keeps the two emitters from drifting, and keeps each refusal a
//! stable diagnostic rather than a broken carrier.

use crate::diagnostic::Diagnostic;
use crate::hir::{ResolvedExprKind, ResolvedProgram, ResolvedTypeDeclarationKind};

/// Refuse every semantic profile the aggregate lane cannot lower.
///
/// The SPX-AI-019 owned-record collection element used to be refused here
/// (`SPX-W125`). It is not any more: this lane lowers it per element through
/// the owned-payload host boundary (SPX-AI-020), so it has nothing left to
/// refuse and every admitted element now executes rather than agreeing by
/// refusal. An element outside the admitted shape is still a front-end
/// diagnostic, and `vec_record_payload` re-derives the same admission at the
/// emission boundary.
pub(super) fn reject_unsupported_profiles(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    if program
        .types
        .iter()
        .any(|item| matches!(item.kind, ResolvedTypeDeclarationKind::Resource { .. }))
    {
        return Err(super::resource_gate());
    }
    Ok(())
}

/// One wording for the scalar and the aggregate lane.
pub(in crate::wasm) fn host_command_refusal() -> Diagnostic {
    Diagnostic::io(
        "SPX-W114",
        "this WebAssembly package cannot read arguments, standard input, the environment or files, or use the network or processes",
    )
    .with_help(
        "`--target web` without `--export` builds a single file that permits only `clock.read`, `fs.read`, `process.args.read`, `process.stdin.read`, `process.environment.read`, `process.stdout.write` and `process.stderr.write`; run any other file with `semaprax run <file>`, or name the function in `command` of a Project `semaprax.toml` with a command `profile` such as `language-command-io.v1`, and build that Project with `--target web`",
    )
}

/// Refuse command input, files, network and processes in a module without the
/// imports and globals of the command lane. Output has its own refusal, and with
/// `web_input` the default Web package supplies what the program needs of it.
pub(super) fn reject_host_commands(
    program: &ResolvedProgram,
    web_input: super::web_input::Needs,
) -> Result<(), Diagnostic> {
    for (function, _) in super::executable_functions(program) {
        let mut pending = vec![&function.body];
        pending.extend(function.requires.iter().chain(&function.ensures));
        while let Some(expression) = pending.pop() {
            let supplied = match &expression.kind {
                ResolvedExprKind::HostCommandCall(call) => {
                    super::text_output::written_bytes(expression).is_some()
                        || web_input.admits(call.operation)
                }
                ResolvedExprKind::Call { callee, .. } => {
                    crate::stdin_stream_ops::pure_by_id(callee.as_str()).is_none()
                }
                _ => true,
            };
            if !supplied {
                return Err(host_command_refusal());
            }
            crate::hir::push_resolved_expression_children_in_authored_order(
                expression,
                &mut pending,
            );
        }
    }
    Ok(())
}
