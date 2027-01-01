//! Single-module v8 and v10 evidence. No project loader, manifest or workspace authority.
use super::{parse, read_input, Destination, Diagnostics, Preview, Report};
use semaprax::{
    diagnostic::Diagnostic,
    digest_hex::LowerHex,
    project::{
        derive_public_api_descriptor, PublicApiSubject, PUBLIC_OWNED_DATA_PROJECT_SCHEMA,
        PUBLIC_OWNED_UTF8_PROJECT_SCHEMA,
    },
};
use semaprax_native_rust_interop::{build_standalone_v10_rust_sdk, build_standalone_v8_rust_sdk};
use semaprax_native_rust_owned_data_package::{
    preview_standalone_signatures, preview_standalone_utf8_signatures,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{ffi::OsString, path::PathBuf, process::ExitCode};

#[derive(Clone, Copy)]
enum Profile {
    Bytes,
    Utf8,
}

impl Profile {
    fn domain(self) -> &'static str {
        match self {
            Self::Bytes => "semaprax.standalone-owned-rust-sdk",
            Self::Utf8 => "semaprax.standalone-owned-utf8-rust-sdk",
        }
    }

    fn schema(self) -> &'static str {
        match self {
            Self::Bytes => PUBLIC_OWNED_DATA_PROJECT_SCHEMA,
            Self::Utf8 => PUBLIC_OWNED_UTF8_PROJECT_SCHEMA,
        }
    }
}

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
fn subject_fact(profile: Profile, role: &str, digest: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(profile.domain().as_bytes());
    hash.update(b".v1\0");
    hash.update(role.as_bytes());
    hash.update(b"\0");
    hash.update(digest.as_bytes());
    format!("sha256:{:x}", LowerHex(hash.finalize()))
}

fn execute(source: &str, options: Options, profile: Profile) -> Result<String, Vec<Diagnostic>> {
    let source_digest = format!("sha256:{:x}", LowerHex(Sha256::digest(source.as_bytes())));
    let subject = PublicApiSubject {
        project_schema: profile.schema(),
        project_revision: &subject_fact(profile, "project", &source_digest),
        workspace_revision: &subject_fact(profile, "workspace", &source_digest),
        project_graph_digest: &subject_fact(profile, "graph", &source_digest),
    };
    let checked = semaprax::check(source, "stdin.spx")?;
    let program = semaprax::hir::resolve(&checked)?;
    let selected = &options.selected;
    let descriptor =
        derive_public_api_descriptor(&program, selected, subject).map_err(|error| vec![error])?;
    let bytes = descriptor.canonical_bytes();
    let digest = descriptor.digest();
    if let Some(output) = options.output {
        let build = match profile {
            Profile::Bytes => build_standalone_v8_rust_sdk,
            Profile::Utf8 => build_standalone_v10_rust_sdk,
        };
        let bundle = build(&program, selected, subject, &bytes, &digest, &output)?;
        return Ok(json!({
            "schema": format!("{}-result.v1",profile.domain()),
            "source_digest": source_digest,
            "descriptor_digest": bundle.descriptor_digest(),
            "crate_name": bundle.crate_name(),
            "manifest_digest": bundle.manifest_digest(),
            "target_triple": bundle.target_triple(),
        })
        .to_string());
    }
    let replay = match profile {
        Profile::Bytes => preview_standalone_signatures,
        Profile::Utf8 => preview_standalone_utf8_signatures,
    };
    let signatures = replay(&bytes, &digest, selected).map_err(|_| {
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
        "schema": format!("{}-preview.v1",profile.domain()),
        "source_digest": source_digest,
        "descriptor_digest": digest,
        "exports": exports,
    })
    .to_string())
}

pub(crate) fn run(args: impl Iterator<Item = OsString>, mode: &str) -> Result<String, ExitCode> {
    let (preview, profile) = match mode {
        "owned" => (false, Profile::Bytes),
        "preview-owned" => (true, Profile::Bytes),
        "owned-utf8" => (false, Profile::Utf8),
        "preview-owned-utf8" => (true, Profile::Utf8),
        _ => return Err(ExitCode::from(2)),
    };
    let options = options(args, preview).ok_or_else(|| {
        eprintln!("SPX-B112: invalid Native Rust SDK {mode} options");
        ExitCode::from(2)
    })?;
    let diagnostics = options.diagnostics;
    let source = read_input(diagnostics)?;
    execute(&source, options, profile).map_err(|errors| {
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
        for role in ["project", "workspace", "graph"] {
            assert_ne!(
                subject_fact(Profile::Bytes, role, digest),
                subject_fact(Profile::Utf8, role, digest)
            );
        }
        assert_ne!(
            subject_fact(Profile::Bytes, "project", digest),
            subject_fact(Profile::Bytes, "graph", digest)
        );
        assert_ne!(
            subject_fact(Profile::Bytes, "project", digest),
            subject_fact(Profile::Bytes, "workspace", digest)
        );
        assert_ne!(
            subject_fact(Profile::Bytes, "graph", digest),
            subject_fact(Profile::Bytes, "workspace", digest)
        );
    }
}
