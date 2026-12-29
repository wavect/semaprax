//! Compatibility entry point for the standalone owned-data SDK evidence.
//!
//! Semantic derivation stays in the root compiler. The cycle-free lower crate
//! independently replays the descriptor and exclusively owns tool execution
//! and publication.

use super::*;

pub fn build_native_rust_owned_data_sdk(
    program: &semaprax::hir::ResolvedProgram,
    selected: &[String],
    subject: semaprax::project::PublicApiSubject<'_>,
    descriptor_bytes: &[u8],
    descriptor_digest: &str,
    output: &Path,
) -> Result<NativeRustOwnedDataSdkBundle, Vec<Diagnostic>> {
    build(
        program,
        selected,
        subject,
        descriptor_bytes,
        descriptor_digest,
        output,
        Provider::Legacy,
    )
}

/// Build standalone evidence using the full v8 result set. Reuse the
/// descriptor-bound emitter without loading or publishing a Project.
pub fn build_standalone_v8_rust_sdk(
    program: &semaprax::hir::ResolvedProgram,
    selected: &[String],
    subject: semaprax::project::PublicApiSubject<'_>,
    descriptor_bytes: &[u8],
    descriptor_digest: &str,
    output: &Path,
) -> Result<NativeRustOwnedDataSdkBundle, Vec<Diagnostic>> {
    if subject.project_schema != semaprax::project::PUBLIC_OWNED_DATA_PROJECT_SCHEMA {
        return Err(vec![error("standalone owned-data SDK requires v8")]);
    }
    build(
        program,
        selected,
        subject,
        descriptor_bytes,
        descriptor_digest,
        output,
        Provider::BoundV8,
    )
}

/// Build standalone evidence using the v10 owned UTF-8 result set. Reuse the
/// descriptor-bound emitter without loading or publishing a Project.
pub fn build_standalone_v10_rust_sdk(
    program: &semaprax::hir::ResolvedProgram,
    selected: &[String],
    subject: semaprax::project::PublicApiSubject<'_>,
    descriptor_bytes: &[u8],
    descriptor_digest: &str,
    output: &Path,
) -> Result<NativeRustOwnedDataSdkBundle, Vec<Diagnostic>> {
    if subject.project_schema != semaprax::project::PUBLIC_OWNED_UTF8_PROJECT_SCHEMA {
        return Err(vec![error("standalone owned-data SDK requires v10")]);
    }
    build(
        program,
        selected,
        subject,
        descriptor_bytes,
        descriptor_digest,
        output,
        Provider::BoundV10,
    )
}

enum Provider {
    Legacy,
    BoundV8,
    BoundV10,
}

fn build(
    program: &semaprax::hir::ResolvedProgram,
    selected: &[String],
    subject: semaprax::project::PublicApiSubject<'_>,
    descriptor_bytes: &[u8],
    descriptor_digest: &str,
    output: &Path,
    kind: Provider,
) -> Result<NativeRustOwnedDataSdkBundle, Vec<Diagnostic>> {
    let descriptor = semaprax::project::replay_public_api_descriptor(
        program,
        selected,
        subject,
        descriptor_bytes,
        descriptor_digest,
    )
    .map_err(|error| vec![error])?;
    if descriptor.canonical_bytes() != descriptor_bytes || descriptor.digest() != descriptor_digest
    {
        return Err(vec![error("owned-data SDK descriptor replay disagrees")]);
    }
    let emit = match kind {
        Provider::BoundV10 => semaprax::codegen::emit_project_v10_native_owned_utf8_provider,
        Provider::Legacy => semaprax::codegen::emit_native_owned_data_provider,
        Provider::BoundV8 => semaprax::codegen::emit_project_v8_native_owned_data_provider,
    };
    let provider = emit(
        program,
        selected,
        subject,
        descriptor_bytes,
        descriptor_digest,
    )
    .map_err(|error| vec![error])?;
    if provider.descriptor() != descriptor_bytes
        || provider.descriptor_digest() != descriptor_digest
    {
        return Err(vec![error(
            "owned-data provider artifact authentication failed",
        )]);
    }
    let provider_bytes = provider.source().as_bytes().to_vec();
    use semaprax_native_rust_owned_data_package::PackageMode;
    let plan = semaprax_native_rust_owned_data_package::PackagePlan::new(
        descriptor_bytes.to_vec(),
        descriptor_digest.to_owned(),
        selected.to_vec(),
        provider_bytes.clone(),
        semaprax_native_rust_owned_data_package::provider_sha256(&provider_bytes),
        match kind {
            Provider::Legacy | Provider::BoundV8 => PackageMode::StandaloneEvidence,
            Provider::BoundV10 => PackageMode::StandaloneUtf8Evidence,
        },
    );
    let publish = match kind {
        Provider::Legacy => semaprax_native_rust_owned_data_package::build_and_publish,
        Provider::BoundV8 | Provider::BoundV10 => {
            semaprax_native_rust_owned_data_package::build_bound_standalone
        }
    };
    let bundle = publish(plan, output).map_err(|failure| vec![lower_error(failure)])?;
    Ok(NativeRustOwnedDataSdkBundle {
        output_directory: bundle.output_directory().to_path_buf(),
        manifest_path: bundle.manifest_path().to_path_buf(),
        manifest_digest: bundle.manifest_digest().to_owned(),
        descriptor_digest: bundle.descriptor_digest().to_owned(),
        crate_name: bundle.crate_name().to_owned(),
        target_triple: bundle.target_triple().to_owned(),
    })
}

fn lower_error(failure: semaprax_native_rust_owned_data_package::PackageError) -> Diagnostic {
    use semaprax_native_rust_owned_data_package::PackageErrorKind;

    match failure.kind() {
        PackageErrorKind::Descriptor | PackageErrorKind::Provider => {
            error("owned-data SDK lower replay failed")
        }
        PackageErrorKind::ToolConfiguration | PackageErrorKind::Publication => {
            Diagnostic::io("SPX-I234", "Native Rust owned-data SDK publication failed")
        }
    }
}

fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-B114", message)
}
