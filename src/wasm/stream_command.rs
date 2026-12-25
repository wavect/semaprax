//! The package of a Project command: one that streams its standard input, or a
//! source command.
//!
//! `app.wasm` and `semaprax.js` are the module and the loader of the default Web
//! package, with the reader of `stdin_stream_provider.mjs`. `semaprax.command.js`
//! runs them in Node.js with the statuses of the native executable. A source command
//! has no such program, as nothing here reads files like the native host does: its
//! embedder gives them as the option `files`. The manifest
//! profile decides which commands get here; this repeats the checks of the native
//! route, so neither accepts a program that the other refuses.

use std::path::Path;

use sha2::{Digest, Sha256};

use super::{aggregate, json_strings, legacy_web_output, web_import_inventory, web_runtime};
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
    declarations: &'static str,
    /// The program for Node.js.
    command: Option<String>,
    package: String,
}

const BINDINGS: &str =
    "export { instantiate, instantiateBytes, semanticStatus } from \"./semaprax.js\";\n";
const DECLARATIONS: &str = include_str!("stream_command.d.ts");
const SOURCE_DECLARATIONS: &str = include_str!("source_command.d.ts");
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
    let streams = crate::stdin_stream_ops::resolved_program_uses(program);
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
            (!streams || program.permits == permits)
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
                "a command package requires the permits of its profile and an explicit stable-ID command `fn () -> i64` or `fn () -> bool`",
            )
        })?;
    if streams {
        crate::command_io_ops::validate_operation_profile(
            program,
            &function.id,
            CommandOperationProfile::StdinStreamV1,
        )?;
    } else {
        crate::source_command::validate_authority(program)?;
    }
    let wasm = aggregate::text_output::emit_web_command(program, &function.id)?;
    let uses_owned_vec = web_import_inventory::admit(&wasm, false)?;
    let sha256 = format!("{:x}", crate::digest_hex::LowerHex(Sha256::digest(&wasm)));
    let runtime = web_runtime(program, program, &wasm, uses_owned_vec, false, true)
        .replace("__SEMAPRAX_OWNED_EXPORTS__", "Object.freeze({})")
        .replace("__SEMAPRAX_WASM_SHA256__", &sha256);
    let result = if function.return_type == ResolvedType::Bool {
        "bool"
    } else {
        "i64"
    };
    let metadata = format!(
        "{{\"schema\":\"{}\",\"package\":{},\"version\":{},\"profile\":{},\"command\":{},\"input\":{},\"input_bounds\":{{\"max_args\":16,\"cumulative_argument_bytes\":{MAX_INPUT_BYTES}{}}},\"capabilities\":{},\"transcripts\":{{\"policy\":\"success-only.v1\",\"combined_max_bytes\":{MAX_OUTPUT_BYTES}}},\"result\":\"{result}\",\"exits\":{},\"project_revision\":{},\"workspace_revision\":{},\"project_graph_digest\":{},\"wasm\":{{\"path\":\"app.wasm\",\"sha256\":\"{sha256}\"}}}}\n",
        if streams {
            "semaprax.stdin-stream-command.v1"
        } else {
            "semaprax.source-command.v1"
        },
        quote_json(identity.package),
        identity.version.map_or("null".to_owned(), quote_json),
        quote_json(identity.profile),
        quote_json(identity.command),
        quote_json(if streams {
            INPUT_PROFILE
        } else {
            crate::project::PROJECT_SOURCE_COMMAND_INPUT_V1
        }),
        if streams {
            format!(",\"stdin_chunk_bytes\":{CHUNK_BYTES}")
        } else {
            String::new()
        },
        json_strings(&program.permits),
        if result == "bool" {
            "{\"true\":0,\"false\":1,\"adapter_failure\":2}"
        } else if streams {
            "{\"value\":\"0..=255\",\"adapter_failure\":2}"
        } else {
            "{\"value\":\"0..=255\"}"
        },
        quote_json(identity.project_revision),
        quote_json(identity.workspace_revision),
        quote_json(identity.project_graph_digest),
    );
    Ok(Prepared {
        wasm,
        runtime,
        metadata,
        declarations: if streams {
            DECLARATIONS
        } else {
            SOURCE_DECLARATIONS
        },
        command: streams.then(|| CLI.replace("__SEMAPRAX_COMMAND_RESULT__", result)),
        package: package_json(identity, streams),
    })
}

/// A Project without a version installs from its folder or tarball, and `private`
/// keeps the registry closed to it.
fn package_json(identity: &Identity<'_>, streams: bool) -> String {
    let (version, private) = match identity.version {
        Some(version) => (version, ""),
        None => ("0.0.0", "\"private\":true,"),
    };
    let name = quote_json(identity.package);
    let bin = if streams {
        format!("\"bin\":{{{name}:\"./semaprax.command.js\"}},")
    } else {
        String::new()
    };
    format!(
        "{{\"name\":{name},\"version\":{},{private}\"type\":\"module\",\"sideEffects\":false,{bin}\"exports\":{{\".\":{{\"types\":\"./semaprax.bindings.d.ts\",\"import\":\"./semaprax.bindings.js\"}},\"./app.wasm\":\"./app.wasm\",\"./manifest\":\"./semaprax.command.json\"}},\"types\":\"./semaprax.bindings.d.ts\",\"engines\":{{\"node\":\">=22\"}}}}\n",
        quote_json(version),
    )
}

impl Prepared {
    pub(crate) fn publish(&self, output: &Path) -> Result<(), Diagnostic> {
        let mut artifacts = vec![
            (
                "app.wasm",
                self.wasm.as_slice(),
                "SPX-I302",
                "WebAssembly module",
            ),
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
                self.declarations.as_bytes(),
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
                "package.json",
                self.package.as_bytes(),
                "SPX-I306",
                "web package metadata",
            ),
        ];
        if let Some(command) = &self.command {
            artifacts.push((
                "semaprax.command.js",
                command.as_bytes(),
                "SPX-I303",
                "command program",
            ));
        }
        legacy_web_output::publish(output, &artifacts)
    }
}
