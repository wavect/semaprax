//! Compiler and archiver selection for native provider fixtures.
use std::path::PathBuf;

/// Resolve the executable before passing its path to the publication command.
///
/// The publication authority holds a prepared tool image, so a configured
/// `/usr/bin/clang` that is a symlink to the versioned binary is refused. Both
/// the configured value and the fallbacks are canonicalized before use.
pub(crate) fn configured_tool(variable: &str, candidates: &[&str]) -> PathBuf {
    if let Some(configured) = std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_file())
    {
        // The Windows archiver is held as configured; canonicalizing it there
        // rewrites the verbatim prefix the toolchain expects.
        #[cfg(windows)]
        if variable == "SEMAPRAX_ARCHIVER" {
            return configured;
        }
        if let Ok(canonical) = configured.canonicalize() {
            return canonical;
        }
    }
    candidates
        .iter()
        .map(PathBuf::from)
        .filter_map(|path| path.canonicalize().ok())
        .find(|path| path.is_absolute() && path.is_file())
        .unwrap_or_else(|| panic!("{variable} must name an installed absolute tool"))
}

#[allow(
    dead_code,
    reason = "the standalone SDK has its own Windows archiver policy"
)]
pub(crate) fn bind_project_tools(command: &mut std::process::Command) {
    let clang = configured_tool("CLANG", &["/usr/bin/clang"]);
    let archiver = if cfg!(target_os = "macos") {
        configured_tool("SEMAPRAX_ARCHIVER", &["/usr/bin/libtool"])
    } else {
        configured_tool("SEMAPRAX_ARCHIVER", &["/usr/bin/ar", "/bin/ar"])
    };
    command
        .env("CLANG", clang)
        .env("SEMAPRAX_ARCHIVER", archiver);
}
