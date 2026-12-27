//! Public validation entry; all effectful work is delegated to the private authority.

use super::authority::build_native_rust_sdk_inner;
use super::*;

/// Builds and publishes one fresh, current-host Native Rust SDK package.
pub fn build_native_rust_sdk(
    source: &str,
    source_path: &Path,
    options: NativeRustSdkOptions,
    output: &Path,
) -> Result<NativeRustSdkBundle, Vec<Diagnostic>> {
    let program = check_source(source, source_path)?;
    build_native_rust_sdk_inner(&program, options, output)
        .map_err(PublicBuildError::into_diagnostics)
}

pub(super) fn check_source(
    source: &str,
    source_path: &Path,
) -> Result<crate::ast::Program, Vec<Diagnostic>> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(vec![sdk_error("Native Rust SDK source exceeds its bound")]);
    }
    semaprax::check(source, source_path)
}

pub(super) fn selection(
    options: NativeRustSdkOptions,
) -> Result<(NativeRustSdkOptions, &'static str), Diagnostic> {
    let options = NativeRustSdkOptions {
        exports: canonical_values(options.exports, MAX_EXPORTS)?,
        imports: canonical_values(options.imports, MAX_IMPORTS)?,
        capabilities: canonical_values(options.capabilities, MAX_EFFECTS)?,
    };
    if options.exports.is_empty()
        || options
            .exports
            .iter()
            .any(|id| options.imports.binary_search(id).is_ok())
    {
        return Err(sdk_error(
            "Native Rust SDK export and import selections are invalid",
        ));
    }
    let target = target_triple()
        .ok_or_else(|| sdk_error("Native Rust SDK current target is unsupported"))?;
    Ok((options, target))
}

pub(super) fn source_spec(
    program: &crate::ast::Program,
    target: &str,
    options: &NativeRustSdkOptions,
) -> Result<(String, String), Diagnostic> {
    let canonical_source = semaprax::format::canonical(program);
    let revision = domain_digest(SOURCE_DOMAIN, canonical_source.as_bytes());
    let spec = descriptor::canonical_spec(&program.module, &revision, target, options)?;
    Ok((revision, spec))
}
