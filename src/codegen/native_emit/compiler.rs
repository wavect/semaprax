use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::Command;

use crate::diagnostic::Diagnostic;

use super::native_scratch;

pub(in crate::codegen) fn write_and_compile_c(
    c_source: &str,
    output: &Path,
) -> Result<(), Diagnostic> {
    write_and_compile_c_with_mode(c_source, output, false)
}

pub(in crate::codegen) fn write_and_compile_c_with_mode(
    c_source: &str,
    output: &Path,
    native_command: bool,
) -> Result<(), Diagnostic> {
    write_and_compile_c_with_runner(c_source, output, native_command, Command::output)
}

/// [`write_and_compile_c`] without optimization, for `build --dev` only.
pub(in crate::codegen) fn write_and_compile_c_for_dev(
    c_source: &str,
    output: &Path,
) -> Result<(), Diagnostic> {
    compile_c_at("-O0", c_source, output, false, &[], Command::output)
}

pub(in crate::codegen) fn write_compile_and_publish_c(
    c_source: &str,
    output: &mut File,
    native_command: bool,
) -> Result<(), Diagnostic> {
    write_compile_and_publish_c_with_libraries(c_source, output, native_command, &[])
}

/// Bounded Language Network I/O v1 owns a resolver worker wherever POSIX
/// threads exist, so its translation unit links the platform thread library.
/// No other native command profile does, and the `_WIN32` branch of that
/// runtime has no worker and no such dependency.
pub(in crate::codegen) fn write_compile_and_publish_c_with_threads(
    c_source: &str,
    output: &mut File,
) -> Result<(), Diagnostic> {
    #[cfg(not(windows))]
    let libraries: &[&str] = &["pthread"];
    #[cfg(windows)]
    let libraries: &[&str] = &[];
    write_compile_and_publish_c_with_libraries(c_source, output, true, libraries)
}

pub(in crate::codegen) fn write_compile_and_publish_c_with_curl(
    c_source: &str,
    output: &mut File,
) -> Result<(), Diagnostic> {
    write_compile_and_publish_c_with_libraries(c_source, output, true, &["curl"])
}

fn write_compile_and_publish_c_with_libraries(
    c_source: &str,
    output: &mut File,
    native_command: bool,
    libraries: &[&str],
) -> Result<(), Diagnostic> {
    let leaf = format!("program{}", std::env::consts::EXE_SUFFIX);
    let mut artifact = native_scratch::Scratch::create(&leaf, None).map_err(|error| {
        Diagnostic::io(
            "SPX-I301",
            format!("cannot create native artifact scratch: {error}"),
        )
    })?;
    write_and_compile_c_with_libraries(c_source, artifact.path(), native_command, libraries)?;
    artifact.seal().map_err(|error| {
        Diagnostic::io(
            "SPX-I301",
            format!("cannot authenticate compiled native artifact: {error}"),
        )
    })?;
    let mut compiled = File::open(artifact.path()).map_err(|error| {
        Diagnostic::io(
            "SPX-I301",
            format!("cannot open compiled native artifact: {error}"),
        )
    })?;
    let metadata = compiled.metadata().map_err(|error| {
        Diagnostic::io(
            "SPX-I301",
            format!("cannot inspect compiled native artifact: {error}"),
        )
    })?;
    io::copy(&mut compiled, output).map_err(|error| {
        Diagnostic::io(
            "SPX-I301",
            format!("cannot publish native artifact bytes: {error}"),
        )
    })?;
    output
        .set_permissions(metadata.permissions())
        .map_err(|error| {
            Diagnostic::io(
                "SPX-I301",
                format!("cannot publish native artifact permissions: {error}"),
            )
        })?;
    output.flush().map_err(|error| {
        Diagnostic::io(
            "SPX-I301",
            format!("cannot flush native artifact publication: {error}"),
        )
    })?;
    let _ = artifact.cleanup();
    Ok(())
}

pub(in crate::codegen) fn write_and_compile_c_with_curl(
    c_source: &str,
    output: &Path,
) -> Result<(), Diagnostic> {
    write_and_compile_c_with_libraries(c_source, output, true, &["curl"])
}

fn write_and_compile_c_with_libraries(
    c_source: &str,
    output: &Path,
    native_command: bool,
    libraries: &[&str],
) -> Result<(), Diagnostic> {
    write_and_compile_c_with_runner_and_libraries(
        c_source,
        output,
        native_command,
        libraries,
        Command::output,
    )
}

pub(super) fn write_and_compile_c_with_runner(
    c_source: &str,
    output: &Path,
    native_command: bool,
    run: impl FnOnce(&mut Command) -> std::io::Result<std::process::Output>,
) -> Result<(), Diagnostic> {
    write_and_compile_c_with_runner_and_libraries(c_source, output, native_command, &[], run)
}

fn write_and_compile_c_with_runner_and_libraries(
    c_source: &str,
    output: &Path,
    native_command: bool,
    libraries: &[&str],
    run: impl FnOnce(&mut Command) -> std::io::Result<std::process::Output>,
) -> Result<(), Diagnostic> {
    compile_c_at("-O2", c_source, output, native_command, libraries, run)
}

fn compile_c_at(
    optimization: &str,
    c_source: &str,
    output: &Path,
    native_command: bool,
    libraries: &[&str],
    run: impl FnOnce(&mut Command) -> std::io::Result<std::process::Output>,
) -> Result<(), Diagnostic> {
    let mut scratch = native_scratch::Scratch::create("source.c", Some(c_source.as_bytes()))
        .map_err(|error| {
            Diagnostic::io(
                "SPX-I101",
                format!("cannot create temporary C source: {error}"),
            )
        })?;
    scratch.seal().map_err(|error| {
        Diagnostic::io(
            "SPX-I101",
            format!("cannot authenticate temporary C source: {error}"),
        )
    })?;
    let mut compiler = Command::new("clang");
    // A tool must not be able to extend the supervisor's scratch inventory.
    compiler.env_remove(native_scratch::INVENTORY_KEY);
    compiler.args([
        "-std=c11",
        optimization,
        "-Wall",
        "-Wextra",
        "-Werror",
        // Source-level self-comparisons are legal and meaningful (notably for
        // floating-point NaN tests). Generated locals preserve that spelling,
        // so this warning is not a backend-quality failure.
        "-Wno-tautological-compare",
    ]);
    #[cfg(all(windows, target_env = "gnu"))]
    if native_command {
        compiler.arg("-municode");
    }
    #[cfg(not(all(windows, target_env = "gnu")))]
    let _ = native_command;
    #[cfg(unix)]
    if c_source.contains("#define SPX_SCOPED_WORKER 1\n") {
        compiler.arg("-pthread");
    }
    compiler.arg(scratch.path()).arg("-o").arg(output);
    for library in libraries {
        compiler.arg(format!("-l{library}"));
    }
    #[cfg(feature = "unstable-workflow-profiling")]
    crate::workflow_profile::native_build::tool(&compiler, scratch.path(), output, c_source);
    let result = run(&mut compiler).map_err(|error| {
        Diagnostic::io(
            "SPX-B101",
            format!("failed to start clang; install a C11 toolchain: {error}"),
        )
    })?;
    #[cfg(feature = "unstable-workflow-profiling")]
    crate::workflow_profile::native_build::lap(
        crate::workflow_profile::native_build::Phase::ToolProcess,
    );
    if !result.status.success() {
        return Err(Diagnostic::io(
            "SPX-B102",
            format!(
                "native backend failed:\n{}",
                String::from_utf8_lossy(&result.stderr)
            ),
        ));
    }
    // A failed or uncertain compiler run retains all source scratch. Successful
    // cleanup remains best-effort and cannot replace the compiler outcome.
    let _ = scratch.cleanup();
    Ok(())
}
