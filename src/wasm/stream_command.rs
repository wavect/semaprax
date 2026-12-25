//! The package of a Project command that streams its standard input.
//!
//! `app.wasm` and `semaprax.js` are the module and the loader of the default Web
//! package, with the reader of `stdin_stream_provider.mjs`. `semaprax.command.js`
//! runs them in Node.js with the statuses of the native executable. The manifest
//! profile decides which commands get here; this repeats the checks of the native
//! route, so neither accepts a program that the other refuses.

use std::path::Path;

use sha2::{Digest, Sha256};

use super::{aggregate, legacy_web_output, web_import_inventory, web_runtime};
use crate::command_io_ops::{
    CommandOperationProfile, ARGS_READ_EFFECT, MAX_INPUT_BYTES, MAX_OUTPUT_BYTES,
    STDERR_WRITE_EFFECT, STDIN_READ_EFFECT, STDOUT_WRITE_EFFECT,
};
use crate::diagnostic::{quote_json, Diagnostic};
use crate::hir::{IdentityOrigin, ResolvedProgram, ResolvedType};
use crate::stdin_stream_ops::{CHUNK_BYTES, INPUT_PROFILE};

/// The manifest facts and revisions of one build.
pub(crate) struct Identity<'a> {
    pub(crate) package: &'a str,
    pub(crate) version: Option<&'a str>,
    pub(crate) profile: &'a str,
    pub(crate) command: &'a str,
    pub(crate) project_revision: &'a str,
    pub(crate) workspace_revision: &'a str,
    pub(crate) project_graph_digest: &'a str,
}

pub(crate) struct Prepared {
    wasm: Vec<u8>,
    runtime: String,
    metadata: String,
    command: String,
    package: String,
}

const BINDINGS: &str =
    "export { instantiate, instantiateBytes, semanticStatus } from \"./semaprax.js\";\n";
const DECLARATIONS: &str = include_str!("stream_command.d.ts");
const CLI: &str = include_str!("stream_command_cli.js");

pub(crate) fn prepare(
    program: &ResolvedProgram,
    identity: &Identity<'_>,
) -> Result<Prepared, Diagnostic> {
    crate::hir::validate(program)?;
    if program
        .interfaces
        .iter()
        .flat_map(|interface| &interface.imports)
        .any(|import| import.native_rust)
    {
        return Err(Diagnostic::io(
            "SPX-W114",
            "Native Rust imports are unavailable for WebAssembly targets",
        ));
    }
    let permits = [
        ARGS_READ_EFFECT,
        STDERR_WRITE_EFFECT,
        STDIN_READ_EFFECT,
        STDOUT_WRITE_EFFECT,
    ];
    let command = program.selected_function_id(identity.command);
    let function = program
        .functions
        .iter()
        .find(|function| &function.id == command.as_ref())
        .filter(|function| {
            program.permits == permits
                && function.params.is_empty()
                && matches!(function.return_type, ResolvedType::I64 | ResolvedType::Bool)
                && program
                    .declarations
                    .declaration(&function.id)
                    .is_some_and(|found| found.identity_origin == IdentityOrigin::Explicit)
        })
        .ok_or_else(|| {
            Diagnostic::io(
                "SPX-W114",
                "a streaming command package requires the canonical command-I/O permits and an explicit stable-ID command `fn () -> i64` or `fn () -> bool`",
            )
        })?;
    crate::command_io_ops::validate_operation_profile(
        program,
        &function.id,
        CommandOperationProfile::StdinStreamV1,
    )?;
    let wasm = aggregate::text_output::emit_web_command(program, &function.id)?;
    let uses_owned_vec = web_import_inventory::admit(&wasm, false)?;
    let sha256 = format!("{:x}", crate::digest_hex::LowerHex(Sha256::digest(&wasm)));
    let runtime = web_runtime(program, program, &wasm, uses_owned_vec, false)
        .replace("__SEMAPRAX_OWNED_EXPORTS__", "Object.freeze({})")
        .replace("__SEMAPRAX_WASM_SHA256__", &sha256);
    let result = if function.return_type == ResolvedType::Bool {
        "bool"
    } else {
        "i64"
    };
    let metadata = format!(
        "{{\"schema\":\"semaprax.stdin-stream-command.v1\",\"package\":{},\"version\":{},\"profile\":{},\"command\":{},\"input\":{},\"input_bounds\":{{\"max_args\":16,\"cumulative_argument_bytes\":{MAX_INPUT_BYTES},\"stdin_chunk_bytes\":{CHUNK_BYTES}}},\"capabilities\":[{}],\"transcripts\":{{\"policy\":\"success-only.v1\",\"combined_max_bytes\":{MAX_OUTPUT_BYTES}}},\"result\":\"{result}\",\"exits\":{},\"project_revision\":{},\"workspace_revision\":{},\"project_graph_digest\":{},\"wasm\":{{\"path\":\"app.wasm\",\"sha256\":\"{sha256}\"}}}}\n",
        quote_json(identity.package),
        identity.version.map_or("null".to_owned(), quote_json),
        quote_json(identity.profile),
        quote_json(identity.command),
        quote_json(INPUT_PROFILE),
        permits.map(quote_json).join(","),
        if result == "bool" {
            "{\"true\":0,\"false\":1,\"adapter_failure\":2}"
        } else {
            "{\"value\":\"0..=255\",\"adapter_failure\":2}"
        },
        quote_json(identity.project_revision),
        quote_json(identity.workspace_revision),
        quote_json(identity.project_graph_digest),
    );
    Ok(Prepared {
        wasm,
        runtime,
        metadata,
        command: CLI.replace("__SEMAPRAX_COMMAND_RESULT__", result),
        package: package_json(identity),
    })
}

/// A Project without a version installs from its folder or tarball, and `private`
/// keeps the registry closed to it.
fn package_json(identity: &Identity<'_>) -> String {
    let (version, private) = match identity.version {
        Some(version) => (version, ""),
        None => ("0.0.0", "\"private\":true,"),
    };
    let name = quote_json(identity.package);
    format!(
        "{{\"name\":{name},\"version\":{},{private}\"type\":\"module\",\"sideEffects\":false,\"bin\":{{{name}:\"./semaprax.command.js\"}},\"exports\":{{\".\":{{\"types\":\"./semaprax.bindings.d.ts\",\"import\":\"./semaprax.bindings.js\"}},\"./app.wasm\":\"./app.wasm\",\"./manifest\":\"./semaprax.command.json\"}},\"types\":\"./semaprax.bindings.d.ts\",\"engines\":{{\"node\":\">=22\"}}}}\n",
        quote_json(version),
    )
}

impl Prepared {
    pub(crate) fn publish(&self, output: &Path) -> Result<(), Diagnostic> {
        legacy_web_output::publish(
            output,
            &[
                ("app.wasm", &self.wasm, "SPX-I302", "WebAssembly module"),
                (
                    "semaprax.js",
                    self.runtime.as_bytes(),
                    "SPX-I303",
                    "browser runtime",
                ),
                (
                    "semaprax.bindings.js",
                    BINDINGS.as_bytes(),
                    "SPX-I303",
                    "web package bindings",
                ),
                (
                    "semaprax.bindings.d.ts",
                    DECLARATIONS.as_bytes(),
                    "SPX-I303",
                    "web package declarations",
                ),
                (
                    "semaprax.command.json",
                    self.metadata.as_bytes(),
                    "SPX-I305",
                    "command manifest",
                ),
                (
                    "semaprax.command.js",
                    self.command.as_bytes(),
                    "SPX-I303",
                    "command program",
                ),
                (
                    "package.json",
                    self.package.as_bytes(),
                    "SPX-I306",
                    "web package metadata",
                ),
            ],
        )
    }
}
