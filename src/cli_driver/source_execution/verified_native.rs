//! One verification for both the check and the C of a single-file build.
use super::*;

/// Read, parse and verify `path`, and report what is refused.
pub(super) fn checked(path: &Path, json: bool) -> Result<(verify::VerifiedSource, String), u8> {
    let (program, text) = load_with_text(path).map_err(|errors| report(&errors, json))?;
    #[cfg(feature = "unstable-workflow-profiling")]
    native_profile::lap(native_profile::Phase::Frontend);
    let source = verify::VerifiedSource::check(program);
    #[cfg(feature = "unstable-workflow-profiling")]
    native_profile::lap(native_profile::Phase::Verification);
    source
        .map(|source| (source, text))
        .map_err(|diagnostics| report(&diagnostics, json))
}

/// The C source of a checked program that `build` publishes. A program that
/// writes files or reads the environment takes `--allow-write`, `--allow-read`
/// and `--allow-env` itself. As in [`or_what_main_reaches`], a refused program
/// is tried again without what `main` does not reach. That part is another
/// program, so it is verified on its own. A `dev` build keeps the whole runtime
/// of a small command: at `-O0`, finding what to leave out costs more.
pub(super) fn native_source(
    source: &verify::VerifiedSource,
    dev: bool,
) -> Result<String, Diagnostic> {
    let program = source.program();
    let emitted = if semaprax::source_grants::selects(&program.permits) {
        codegen::emit_c_with_source_grants(program)
    } else if semaprax::source_command::runs_as_command(&program.permits) {
        if dev {
            codegen::emit_verified_c_with_source_command(source)
        } else {
            codegen::emit_verified_build_c_with_source_command(source)
        }
    } else {
        codegen::emit_verified_c(source)
    };
    emitted.or_else(|error| match project::without_unreached(program, &[]) {
        Some(part) => native_source_of(&part),
        None => Err(error),
    })
}

/// The C of a program that carries no verified status, so its emitter verifies
/// it: a joined Project, or the part of a refused program that `main` reaches.
pub(super) fn native_source_of(program: &semaprax::ast::Program) -> Result<String, Diagnostic> {
    if semaprax::source_grants::selects(&program.permits) {
        codegen::emit_c_with_source_grants(program)
    } else if semaprax::source_command::runs_as_command(&program.permits) {
        codegen::emit_c_with_source_command(program)
    } else {
        codegen::emit_c(program)
    }
}

pub(super) fn product_name(dev: bool) -> &'static str {
    if dev {
        "native development executable"
    } else {
        "native executable"
    }
}
