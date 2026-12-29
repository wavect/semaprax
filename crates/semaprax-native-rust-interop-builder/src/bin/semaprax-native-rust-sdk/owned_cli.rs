//! Single-module v8 evidence. No project loader, manifest or workspace authority.
use super::{parse, read_input, Destination, Diagnostics, Preview, Report};
use semaprax::{
    diagnostic::Diagnostic,
    digest_hex::LowerHex,
    project::{derive_public_api_descriptor, PublicApiSubject, PUBLIC_OWNED_DATA_PROJECT_SCHEMA},
};
use semaprax_native_rust_interop::build_native_rust_owned_data_sdk;
use semaprax_native_rust_owned_data_package::preview_standalone_signatures;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{ffi::OsString, path::PathBuf, process::ExitCode};

struct Options {
    selected: Vec<String>,
    output: Option<PathBuf>,
    diagnostics: Diagnostics,
}

fn options(args: impl Iterator<Item = OsString>, preview: bool) -> Option<Options> {
    let (selection, destination, diagnostics) = parse(args, preview)?;
    if !selection.imports.is_empty()
        || !selection.capabilities.is_empty()
        || !selection.exports.is_sorted()
    {
        return None;
    }
    let output = match destination {
        Destination::Build(path) => Some(path),
        Destination::Preview(Report::Signatures(Preview::Text)) => None,
        Destination::Preview(_) => return None,
    };
    Some(Options {
        selected: selection.exports,
        output,
        diagnostics,
    })
}

// Bind each required descriptor slot to the exact input without making
// three additional passes over potentially large source. These synthetic
// values must never be treated as authenticated Project or Workspace facts.
fn subject_fact(role: &str, digest: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(b"semaprax.standalone-owned-rust-sdk.v1\0");
    hash.update(role.as_bytes());
    hash.update(b"\0");
    hash.update(digest.as_bytes());
    format!("sha256:{:x}", LowerHex(hash.finalize()))
}

fn execute(source: &str, options: Options) -> Result<String, Vec<Diagnostic>> {
    let source_digest = format!("sha256:{:x}", LowerHex(Sha256::digest(source.as_bytes())));
    let subject = PublicApiSubject {
        project_schema: PUBLIC_OWNED_DATA_PROJECT_SCHEMA,
        project_revision: &subject_fact("project", &source_digest),
        workspace_revision: &subject_fact("workspace", &source_digest),
        project_graph_digest: &subject_fact("graph", &source_digest),
    };
    let checked = semaprax::check(source, "stdin.spx")?;
    let program = semaprax::hir::resolve(&checked)?;
    let selected = &options.selected;
    let descriptor =
        derive_public_api_descriptor(&program, selected, subject).map_err(|error| vec![error])?;
    let bytes = descriptor.canonical_bytes();
    let digest = descriptor.digest();
    if let Some(output) = options.output {
        let bundle = build_native_rust_owned_data_sdk(
            &program, selected, subject, &bytes, &digest, &output,
        )?;
        return Ok(json!({
            "schema": "semaprax.standalone-owned-rust-sdk-result.v1",
            "source_digest": source_digest,
            "descriptor_digest": bundle.descriptor_digest(),
            "crate_name": bundle.crate_name(),
            "manifest_digest": bundle.manifest_digest(),
            "target_triple": bundle.target_triple(),
        })
        .to_string());
    }
    let signatures = preview_standalone_signatures(&bytes, &digest, selected).map_err(|_| {
        vec![Diagnostic::io(
            "SPX-B114",
            "owned-data SDK descriptor replay failed",
        )]
    })?;
    let exports = signatures
        .into_iter()
        .map(|(id, signature)| json!({ "id": id, "signature": signature }))
        .collect::<Vec<_>>();
    Ok(json!({
        "schema": "semaprax.standalone-owned-rust-sdk-preview.v1",
        "source_digest": source_digest,
        "descriptor_digest": digest,
        "exports": exports,
    })
    .to_string())
}

pub(crate) fn run(args: impl Iterator<Item = OsString>, preview: bool) -> Result<String, ExitCode> {
    let options = options(args, preview).ok_or_else(|| {
        let mode = if preview { "preview-owned" } else { "owned" };
        eprintln!("SPX-B112: invalid Native Rust SDK {mode} options");
        ExitCode::from(2)
    })?;
    let diagnostics = options.diagnostics;
    let source = read_input(diagnostics)?;
    execute(&source, options).map_err(|errors| {
        diagnostics.fail(
            &source,
            &errors,
            "Native Rust owned-data SDK request failed",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_selection_has_no_scalar_callbacks_or_writable_preview() {
        let parse = |args: &[&str]| options(args.iter().map(OsString::from), true);
        let args = ["--stdin", "--export", "a", "--export", "b"];
        assert_eq!(parse(&args).unwrap().selected, ["a", "b"]);
        for suffix in [
            &["--import", "callback"][..],
            &["--capability", "host.math"],
            &["--export", "a"],
            &["--export", "aa"],
            &["--json"],
            &["--output", if cfg!(windows) { "C:\\sdk" } else { "/sdk" }],
        ] {
            assert!(parse(&[&args[..], suffix].concat()).is_none());
        }
    }

    #[test]
    fn owned_subject_facts_are_separated_by_role() {
        let digest = "sha256:0123456789abcdef";
        assert_ne!(
            subject_fact("project", digest),
            subject_fact("graph", digest)
        );
        assert_ne!(
            subject_fact("project", digest),
            subject_fact("workspace", digest)
        );
        assert_ne!(
            subject_fact("graph", digest),
            subject_fact("workspace", digest)
        );
    }
}
