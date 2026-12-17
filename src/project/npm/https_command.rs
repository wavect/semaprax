//! Project-v13 fixture-driven HTTPS Client I/O v1 npm carrier.

use std::path::Path;

use sha2::{Digest, Sha256};

use crate::diagnostic::{quote_json, Diagnostic};
use crate::hir::{ResolvedExprKind, ResolvedHostCommandOperation, ResolvedProgram};
use crate::project::{
    ProjectManifest, PROJECT_HTTPS_COMMAND_CAPABILITIES_V1, PROJECT_LANGUAGE_COMMAND_INPUT_V1,
    PROJECT_PROFILE_HTTPS_COMMAND_IO_V1, PROJECT_SCHEMA_V13,
};

use super::data::raw_symbol;
use super::{
    artifact, package_error, payload_digest_artifacts_v12, render_carrier_artifacts,
    valid_package_name, valid_package_semver, valid_sha256_fact, NpmArtifact, NpmBuildIdentity,
    ProjectNpmBuild, PROJECT_NPM_BUILD_SCHEMA_V12,
};

pub(super) const PACKAGE_PATHS: [&str; 6] = [
    "app.wasm",
    "semaprax.js",
    "semaprax.bindings.js",
    "semaprax.bindings.d.ts",
    "semaprax.https.json",
    "package.json",
];

pub(super) fn prepare(
    manifest: &ProjectManifest,
    program: &ResolvedProgram,
    project_revision: &str,
    workspace_revision: &str,
    project_graph_digest: &str,
    max_bytes: usize,
) -> Result<ProjectNpmBuild, Diagnostic> {
    if !manifest.is_v13()
        || manifest.profile() != Some(PROJECT_PROFILE_HTTPS_COMMAND_IO_V1)
        || manifest.command_input() != Some(PROJECT_LANGUAGE_COMMAND_INPUT_V1)
        || !manifest
            .capabilities()
            .iter()
            .map(String::as_str)
            .eq(PROJECT_HTTPS_COMMAND_CAPABILITIES_V1)
        || manifest.command() != manifest.web_exports().first().map(String::as_str)
        || manifest.web_exports().len() != 1
    {
        return Err(package_error(
            "HTTPS npm package requires the exact Project v13 profile",
        ));
    }
    let version = manifest
        .package_version()
        .ok_or_else(|| package_error("HTTPS npm package requires a version"))?;
    super::validate_carrier_limit(0, max_bytes)?;
    let command = manifest
        .command()
        .ok_or_else(|| package_error("HTTPS npm package requires a command"))?;
    let wasm = crate::wasm::emit_resolved_https_command_io_v1(program, command)?;
    let recipe = super::render_semantic_recipe(program)?;
    let artifacts = render_package(
        manifest.name(),
        version,
        command,
        &wasm,
        requires_fixture_v4(program),
    );
    let artifact_bytes = artifacts.iter().try_fold(0usize, |total, item| {
        total
            .checked_add(item.bytes.len())
            .filter(|value| *value <= max_bytes)
            .ok_or_else(|| package_error("HTTPS npm artifacts exceed the trusted limit"))
    })?;
    let identity = NpmBuildIdentity {
        project_schema: manifest.schema(),
        package: manifest.name(),
        version,
        project_revision,
        workspace_revision,
        project_graph_digest,
        semantic_recipe: &recipe,
    };
    let payload_digest = payload_digest_artifacts_v12(identity, &artifacts);
    let envelope = render_carrier_artifacts(
        PROJECT_NPM_BUILD_SCHEMA_V12,
        identity,
        &artifacts,
        artifact_bytes,
        &payload_digest,
    );
    super::validate_carrier_limit(envelope.len(), max_bytes)?;
    let build = ProjectNpmBuild {
        envelope,
        payload_digest,
        artifact_bytes,
        max_bytes,
        trusted: super::trusted_binding(identity),
    };
    build.verify()?;
    Ok(build)
}

fn render_package(
    name: &str,
    version: &str,
    command: &str,
    wasm: &[u8],
    fixture_v4: bool,
) -> [NpmArtifact; 6] {
    let wasm_sha256 = format!("{:x}", crate::digest_hex::LowerHex(Sha256::digest(wasm)));
    let runtime = include_str!("https_runtime.mjs")
        .replace("__SPX_HASH__", &quote_json(&wasm_sha256))
        .replace("__SPX_COMMAND__", &quote_json(&raw_symbol(command)));
    let bindings =
        "export { createFixture, createInvocation, instantiate } from './semaprax.js';\n";
    let declarations = "export interface HttpsFixtureRequest { readonly url: string; readonly response: string; }\nexport interface HttpsPostFixtureRequest { readonly url: string; readonly body: string; readonly response: string; }\nexport interface HttpsFixtureDocumentV3 { readonly schema: 'semaprax.network-fixture.v3'; readonly connections: readonly []; readonly listeners?: readonly []; readonly https: readonly HttpsFixtureRequest[]; }\nexport interface HttpsFixtureDocumentV4 { readonly schema: 'semaprax.network-fixture.v4'; readonly connections: readonly []; readonly listeners?: readonly []; readonly https: readonly HttpsFixtureRequest[]; readonly https_post: readonly HttpsPostFixtureRequest[]; }\nexport type HttpsFixtureDocument = HttpsFixtureDocumentV3 | HttpsFixtureDocumentV4;\nexport interface HttpsCommandResult { readonly result: boolean; readonly stdout: Uint8Array; readonly stderr: Uint8Array; }\nexport declare function createFixture(document: HttpsFixtureDocument): object;\nexport declare function createInvocation(argv: readonly string[], stdin: Uint8Array, fixture: object): object;\nexport declare function instantiate(wasm: Uint8Array, invocation: object): Promise<HttpsCommandResult>;\n";
    let provider = if fixture_v4 {
        "fixture-only.v4"
    } else {
        "fixture-only.v3"
    };
    let metadata = format!(
        "{{\"schema\":\"semaprax.https-command-io.v1\",\"package\":{},\"version\":{},\"command\":{},\"input\":\"argv-utf8+stdin-bytes.v1\",\"provider\":{},\"capabilities\":[\"network.http\",\"process.args.read\",\"process.stderr.write\",\"process.stdin.read\",\"process.stdout.write\"],\"wasm\":{{\"path\":\"app.wasm\",\"sha256\":{}}}}}\n",
        quote_json(name),
        quote_json(version),
        quote_json(command),
        quote_json(provider),
        quote_json(&wasm_sha256)
    );
    let package = format!(
        "{{\"name\":{},\"version\":{},\"type\":\"module\",\"sideEffects\":false,\"exports\":{{\".\":{{\"types\":\"./semaprax.bindings.d.ts\",\"import\":\"./semaprax.bindings.js\"}},\"./app.wasm\":\"./app.wasm\",\"./manifest\":\"./semaprax.https.json\"}}}}\n",
        quote_json(name),
        quote_json(version)
    );
    [
        artifact("app.wasm", wasm),
        artifact("semaprax.js", runtime.as_bytes()),
        artifact("semaprax.bindings.js", bindings.as_bytes()),
        artifact("semaprax.bindings.d.ts", declarations.as_bytes()),
        artifact("semaprax.https.json", metadata.as_bytes()),
        artifact("package.json", package.as_bytes()),
    ]
}

pub(super) fn validate_replayed(
    identity: NpmBuildIdentity<'_>,
    artifacts: &[NpmArtifact; 6],
) -> Result<(), Diagnostic> {
    if identity.project_schema != PROJECT_SCHEMA_V13
        || !valid_package_name(identity.package)
        || !valid_package_semver(identity.version)
        || !valid_sha256_fact(identity.project_revision)
        || !valid_sha256_fact(identity.workspace_revision)
        || !valid_sha256_fact(identity.project_graph_digest)
        || artifacts.iter().map(|item| item.path).ne(PACKAGE_PATHS)
    {
        return Err(package_error("HTTPS npm replay identity is invalid"));
    }
    let metadata: serde_json::Value =
        serde_json::from_slice(artifact_bytes(artifacts, "semaprax.https.json")?)
            .map_err(|_| package_error("HTTPS npm metadata is invalid"))?;
    let command = metadata
        .get("command")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| package_error("HTTPS npm command identity is absent"))?;
    let ast = crate::parse(
        identity.semantic_recipe,
        Path::new("semaprax-project-npm-https-command-recipe.spx"),
    )
    .map_err(|_| package_error("HTTPS npm semantic recipe does not parse"))?;
    let program = crate::hir::resolve(&ast)
        .map_err(|_| package_error("HTTPS npm semantic recipe does not resolve"))?;
    let wasm = crate::wasm::emit_resolved_https_command_io_v1(&program, command)?;
    let expected = render_package(
        identity.package,
        identity.version,
        command,
        &wasm,
        requires_fixture_v4(&program),
    );
    if artifacts != &expected {
        return Err(package_error(
            "HTTPS npm artifacts disagree with semantic replay",
        ));
    }
    Ok(())
}

fn requires_fixture_v4(program: &ResolvedProgram) -> bool {
    program
        .functions
        .iter()
        .chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        )
        .any(|function| {
            let mut found = false;
            crate::hir::function_value::walk(function, |expression| {
                found |= matches!(
                    &expression.kind,
                    ResolvedExprKind::HostCommandCall(call)
                        if call.operation == ResolvedHostCommandOperation::HttpsPost
                );
            });
            found
        })
}

fn artifact_bytes<'a>(artifacts: &'a [NpmArtifact; 6], path: &str) -> Result<&'a [u8], Diagnostic> {
    artifacts
        .iter()
        .find(|artifact| artifact.path == path)
        .map(NpmArtifact::bytes)
        .ok_or_else(|| package_error(format!("HTTPS npm artifact `{path}` is absent")))
}

#[cfg(test)]
#[path = "https_command/tests.rs"]
mod tests;
