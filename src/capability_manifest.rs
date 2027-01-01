//! Deterministic, read-only Build Capability Manifest v1.
//!
//! [`generate`] projects one verified single-file SEMAPRAX module into one
//! canonical compact JSON envelope (`semaprax.capability-manifest.v1`)
//! declaring the EXACT build capabilities the module requires: the module
//! permit inventory, every declared function effect set, every declared
//! interface-import effect set, and an explicit empty-by-default ambient
//! authority assertion over the five admitted domains (`filesystem`, `home`,
//! `network`, `process`, `secrets`). Every capability token anywhere in the
//! module — module permits, interface permits, function effects, and
//! interface-import effects — must fall inside that closed vocabulary or be an
//! effect of the language ([`LANGUAGE_EFFECTS`]); anything else fails the whole
//! command closed before any bytes are emitted. Every language effect that the
//! module requires has a row in `language_effects`, which states for each
//! target whether it is provided, host-bound or unsupported.
//! The ambient authority section is derived only from the required
//! inventories (module permits plus declared function and import effects);
//! an interface permit that no import consumes is still fail-closed-checked
//! but does not by itself mark a domain as declared. Admission mirrors the
//! established scalar projection profile in spirit: signatures, generics,
//! aggregates, and resources are irrelevant here because the manifest speaks
//! only about capabilities, so there are no signature exclusions and no
//! partial manifests.
//!
//! [`verify_envelope`] independently replays one envelope: exact envelope
//! shape, declared byte count, domain-separated payload digest, closed
//! vocabulary over every listed token, and equality of the embedded ambient
//! authority section and language effect rows with their derivation from the
//! listed inventories.
//! [`verify_envelope_against_source`] additionally rebinds the current source
//! bytes to the embedded source digest and fails closed on drift.
//!
//! Diagnostics use the previously unused `SPX-K2xx` family:
//! - `SPX-K201`: invalid options (bounds, malformed values).
//! - `SPX-K202`: a capability token outside the admitted closed vocabulary.
//! - `SPX-K203`: output byte-budget exhaustion (fail-closed, no truncation).
//! - `SPX-K204`: envelope consistency or replay failure.
//!
//! This tranche performs no sandbox enforcement at build time, no dependency
//! resolution, no lockfile or registry work, no network/home/secrets/
//! filesystem/process enforcement machinery, executes nothing, and changes
//! no source.

use std::collections::BTreeSet;
use std::path::Path;

use crate::bounded_output::{bformat, with_limit, BudgetedJoin as _};
use crate::diagnostic::{quote_json, Diagnostic};
use crate::digest_hex::payload_digest as domain_digest;
use crate::{graph, parse, patch, verify};

pub const SCHEMA: &str = "semaprax.capability-manifest.v1";

const DEFAULT_MAX_BYTES: usize = 64 * 1024;

const SOURCE_DIGEST_DOMAIN: &[u8] = b"semaprax.capability-manifest.source.v1\0";
const PAYLOAD_DIGEST_DOMAIN: &[u8] = b"semaprax.capability-manifest.payload.v1\0";

/// Closed vocabulary of admitted ambient-authority capability domains, in
/// canonical bytewise order. A token names a domain when it equals the domain
/// or starts with `<domain>.`.
pub const AMBIENT_DOMAINS: [&str; 5] = ["filesystem", "home", "network", "process", "secrets"];

const AMBIENT_NONE: &str = "none";
const AMBIENT_DECLARED: &str = "declared";

/// The target runs the effect without anything from the caller.
const PROVIDED: &str = "provided";
/// The target runs the effect only with a provider or imports that the caller
/// supplies.
const HOST_BOUND: &str = "host_bound";
/// The target refuses every operation with the effect.
const UNSUPPORTED: &str = "unsupported";

/// The targets of a [`LANGUAGE_EFFECTS`] row, in order: `semaprax run`, the
/// generated C11 program and the Core Wasm module.
const TARGETS: [&str; 3] = ["interpreter", "native", "wasm"];

/// Every effect that an operation of the language needs, in bytewise order,
/// with its status on each of the [`TARGETS`].
const LANGUAGE_EFFECTS: [(&str, [&str; 3]); 20] = [
    (
        crate::source_verify::provider_mode::CLOCK_PINNED,
        [HOST_BOUND, UNSUPPORTED, UNSUPPORTED],
    ),
    (crate::clock_ops::EFFECT, [PROVIDED, PROVIDED, HOST_BOUND]),
    (
        crate::source_verify::provider_mode::FS_ISOLATED,
        [HOST_BOUND, UNSUPPORTED, UNSUPPORTED],
    ),
    (
        crate::filesystem_ops::READ_EFFECT,
        [PROVIDED, PROVIDED, HOST_BOUND],
    ),
    (
        crate::filesystem_ops::WRITE_EFFECT,
        [HOST_BOUND, HOST_BOUND, HOST_BOUND],
    ),
    (
        crate::network_io_ops::NETWORK_ACCEPT_EFFECT,
        [HOST_BOUND, UNSUPPORTED, UNSUPPORTED],
    ),
    (
        crate::network_io_ops::NETWORK_CONNECT_EFFECT,
        [HOST_BOUND, PROVIDED, HOST_BOUND],
    ),
    (
        crate::network_io_ops::NETWORK_HTTP_EFFECT,
        [HOST_BOUND, PROVIDED, HOST_BOUND],
    ),
    (
        crate::source_verify::provider_mode::HTTP_RECORDED,
        [HOST_BOUND, HOST_BOUND, UNSUPPORTED],
    ),
    (
        crate::network_io_ops::NETWORK_LISTEN_EFFECT,
        [HOST_BOUND, UNSUPPORTED, UNSUPPORTED],
    ),
    (
        crate::network_io_ops::NETWORK_READ_EFFECT,
        [HOST_BOUND, PROVIDED, HOST_BOUND],
    ),
    (
        crate::network_io_ops::NETWORK_TLS_EFFECT,
        [HOST_BOUND, UNSUPPORTED, UNSUPPORTED],
    ),
    (
        crate::network_io_ops::NETWORK_WRITE_EFFECT,
        [HOST_BOUND, PROVIDED, HOST_BOUND],
    ),
    (
        crate::command_io_ops::ARGS_READ_EFFECT,
        [PROVIDED, PROVIDED, HOST_BOUND],
    ),
    (
        crate::environment_ops::EFFECT,
        [HOST_BOUND, HOST_BOUND, HOST_BOUND],
    ),
    (
        crate::process_ops::EFFECT,
        [HOST_BOUND, HOST_BOUND, HOST_BOUND],
    ),
    (
        crate::command_io_ops::STDERR_WRITE_EFFECT,
        [PROVIDED, PROVIDED, HOST_BOUND],
    ),
    (
        crate::command_io_ops::STDIN_READ_EFFECT,
        [PROVIDED, PROVIDED, HOST_BOUND],
    ),
    (
        crate::host_io_ops::STDOUT_WRITE_EFFECT,
        [PROVIDED, PROVIDED, HOST_BOUND],
    ),
    (
        crate::random_ops::EFFECT,
        [HOST_BOUND, UNSUPPORTED, HOST_BOUND],
    ),
];

const NONCLAIMS_JSON: &str = "\"no_sandbox_enforcement\",\
\"no_dependency_resolution_or_lockfile\",\
\"no_package_registry_or_hosting\",\
\"no_network_home_secrets_filesystem_or_process_enforcement_machinery\",\
\"no_target_execution\",\
\"read_only_no_source_changes\"";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CapabilityManifestOptions {
    pub max_bytes: usize,
}

impl CapabilityManifestOptions {
    pub fn new(max_bytes: usize) -> Result<Self, Diagnostic> {
        if !(graph::MIN_AGENT_CONTEXT_BYTES..=graph::MAX_AGENT_CONTEXT_BYTES).contains(&max_bytes) {
            return Err(option_error(format!(
                "capability-manifest max_bytes must be between {} and {}",
                graph::MIN_AGENT_CONTEXT_BYTES,
                graph::MAX_AGENT_CONTEXT_BYTES
            )));
        }
        Ok(Self { max_bytes })
    }
}

impl Default for CapabilityManifestOptions {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }
}

fn option_error(message: String) -> Diagnostic {
    Diagnostic::io("SPX-K201", message)
}

fn vocabulary_error(token: &str) -> Diagnostic {
    Diagnostic::io(
        "SPX-K202",
        format!(
            "capability `{token}` is outside the admitted bounded vocabulary {} and is no effect of the language; refusing to emit a manifest",
            AMBIENT_DOMAINS.join(", ")
        ),
    )
}

fn consistency_error(message: String) -> Diagnostic {
    Diagnostic::io("SPX-K204", message)
}

struct ManifestInput {
    module_name: String,
    permits: Vec<String>,
    functions: Vec<Entry>,
    imports: Vec<ImportEntry>,
}

struct Entry {
    stable_id: String,
    name: String,
    effects: Vec<String>,
}

struct ImportEntry {
    stable_id: String,
    name: String,
    interface: String,
    effects: Vec<String>,
}

/// Generate the canonical `semaprax.capability-manifest.v1` envelope JSON for
/// one verified source file.
///
/// Read-only: source bytes must remain unchanged between the snapshot and the
/// final check or generation fails closed.
pub fn generate(
    source_path: &Path,
    options: &CapabilityManifestOptions,
) -> Result<String, Vec<Diagnostic>> {
    let canonical_source_path = patch::canonical_source_path(source_path)?;
    let snapshot = patch::read_source_snapshot(&canonical_source_path)?;
    let program = parse(snapshot.source(), source_path).map_err(|error| vec![error])?;
    let diagnostics = verify::verify(&program);
    if diagnostics.iter().any(|item| item.severity.is_error()) {
        return Err(diagnostics);
    }
    let revision = graph::revision(&program);

    // Every capability token anywhere in the module must sit inside the
    // closed vocabulary or be a language effect; only the required
    // inventories below drive the ambient authority assertion.
    let mut required = BTreeSet::new();
    for permit in &program.permits {
        require_vocabulary(permit)?;
        required.insert(permit.clone());
    }
    let mut permits = program.permits.clone();
    permits.sort_by(|left, right| left.as_bytes().cmp(right.as_bytes()));
    permits.dedup();

    let mut functions = Vec::with_capacity(program.functions.len());
    for function in &program.functions {
        let mut effects = BTreeSet::new();
        for effect in &function.effects {
            require_vocabulary(effect)?;
            required.insert(effect.clone());
            effects.insert(effect.clone());
        }
        functions.push(Entry {
            stable_id: function.stable_id.clone(),
            name: function.name.clone(),
            effects: effects.into_iter().collect(),
        });
    }
    functions.sort_by(|left, right| left.stable_id.as_bytes().cmp(right.stable_id.as_bytes()));

    let mut imports = Vec::new();
    for interface in &program.interfaces {
        for permit in &interface.permits {
            require_vocabulary(permit)?;
        }
        for import in &interface.imports {
            let mut effects = BTreeSet::new();
            for effect in &import.effects {
                require_vocabulary(effect)?;
                required.insert(effect.clone());
                effects.insert(effect.clone());
            }
            imports.push(ImportEntry {
                stable_id: import.stable_id.clone(),
                name: import.name.clone(),
                interface: interface.name.clone(),
                effects: effects.into_iter().collect(),
            });
        }
    }
    imports.sort_by(|left, right| left.stable_id.as_bytes().cmp(right.stable_id.as_bytes()));

    let input = ManifestInput {
        module_name: program.module.clone(),
        permits,
        functions,
        imports,
    };

    let digest = source_digest(snapshot.source());
    let path_text = source_path.display().to_string();
    let (envelope, overflowed) = with_limit(options.max_bytes, || {
        render(&path_text, &revision, &digest, &input, options.max_bytes)
    });
    if overflowed {
        return Err(vec![Diagnostic::io(
            "SPX-K203",
            "capability-manifest output exceeds the max-bytes budget; refusing to truncate"
                .to_owned(),
        )]);
    }
    patch::validate_source_unchanged(&canonical_source_path, &snapshot)?;
    Ok(envelope)
}

/// Independently verify one envelope produced by [`generate`].
///
/// Recomputes the outer payload digest over the exact serialized payload
/// bytes, re-checks the declared byte count, replays the closed-vocabulary
/// admission over every listed capability token, and re-derives the embedded
/// ambient authority section and language effect rows from the listed
/// inventories.
pub fn verify_envelope(envelope: &str) -> Result<(), Diagnostic> {
    let value: serde_json::Value = serde_json::from_str(envelope)
        .map_err(|error| consistency_error(format!("envelope is not valid JSON: {error}")))?;
    let Some(object) = value.as_object() else {
        return Err(consistency_error(
            "envelope must be a JSON object".to_owned(),
        ));
    };
    let keys: Vec<&str> = object.keys().map(String::as_str).collect();
    if keys != ["bytes", "digest", "payload", "schema"] {
        return Err(consistency_error(format!(
            "envelope keys must be exactly [bytes, digest, payload, schema], found {keys:?}"
        )));
    }
    if object["schema"].as_str() != Some(SCHEMA) {
        return Err(consistency_error(format!(
            "envelope schema must be {SCHEMA}"
        )));
    }
    let Some(envelope_digest) = object["digest"].as_str() else {
        return Err(consistency_error(
            "envelope digest must be a string".to_owned(),
        ));
    };
    let Some(declared_bytes) = object["bytes"].as_u64() else {
        return Err(consistency_error(
            "envelope bytes must be an unsigned integer".to_owned(),
        ));
    };
    const PAYLOAD_KEY: &str = "\"payload\":";
    let Some(offset) = envelope.find(PAYLOAD_KEY) else {
        return Err(consistency_error(
            "envelope is missing its payload member".to_owned(),
        ));
    };
    if !envelope.ends_with('}') {
        return Err(consistency_error("envelope must end with `}`".to_owned()));
    }
    let payload = &envelope[offset + PAYLOAD_KEY.len()..envelope.len() - 1];
    if !payload.starts_with('{') || !payload.ends_with('}') {
        return Err(consistency_error(
            "envelope payload must be a JSON object".to_owned(),
        ));
    }
    if declared_bytes != payload.len() as u64 {
        return Err(consistency_error(format!(
            "envelope declares {declared_bytes} payload bytes but {} are present",
            payload.len()
        )));
    }
    let recomputed = domain_digest(PAYLOAD_DIGEST_DOMAIN, payload.as_bytes());
    if envelope_digest != recomputed {
        return Err(consistency_error(
            "envelope digest does not match the exact payload bytes".to_owned(),
        ));
    }
    let payload_value: serde_json::Value = serde_json::from_str(payload)
        .map_err(|error| consistency_error(format!("payload is not valid JSON: {error}")))?;
    if payload_value["schema"].as_str() != Some(SCHEMA) {
        return Err(consistency_error(format!(
            "payload schema must be {SCHEMA}"
        )));
    }
    let mut tokens = BTreeSet::new();
    collect_tokens(payload_value["module_permits"].as_array(), &mut tokens)?;
    let Some(functions) = payload_value["functions"].as_array() else {
        return Err(consistency_error(
            "payload functions must be an array".to_owned(),
        ));
    };
    for function in functions {
        collect_tokens(function["effects"].as_array(), &mut tokens)?;
    }
    let Some(imports) = payload_value["imports"].as_array() else {
        return Err(consistency_error(
            "payload imports must be an array".to_owned(),
        ));
    };
    for import in imports {
        collect_tokens(import["effects"].as_array(), &mut tokens)?;
    }
    for token in &tokens {
        if !admitted(token) {
            return Err(consistency_error(format!(
                "capability `{token}` is outside the admitted bounded vocabulary"
            )));
        }
    }
    let expected_ambient: serde_json::Value =
        serde_json::from_str(&ambient_authority_json(&tokens))
            .expect("derived ambient authority is valid JSON");
    if payload_value["ambient_authority"] != expected_ambient {
        return Err(consistency_error(
            "embedded ambient authority disagrees with its derivation from the declared capabilities".to_owned(),
        ));
    }
    let expected_rows: serde_json::Value = serde_json::from_str(&language_effects_json(&tokens))
        .expect("derived language effects are valid JSON");
    let rows_agree = match payload_value.get("language_effects") {
        Some(rows) => *rows == expected_rows && expected_rows != serde_json::json!([]),
        None => expected_rows == serde_json::json!([]),
    };
    if !rows_agree {
        return Err(consistency_error(
            "embedded language effects disagree with their derivation from the declared capabilities"
                .to_owned(),
        ));
    }
    Ok(())
}

/// Verify one envelope and additionally bind the current bytes of
/// `source_path` to the embedded source digest, failing closed on drift.
pub fn verify_envelope_against_source(
    envelope: &str,
    source_path: &Path,
) -> Result<(), Diagnostic> {
    verify_envelope(envelope)?;
    let current = std::fs::read(source_path).map_err(|error| {
        consistency_error(format!("cannot read {}: {error}", source_path.display()))
    })?;
    let bound = bound_source_digest(envelope)?;
    if bound != domain_digest(SOURCE_DIGEST_DOMAIN, &current) {
        return Err(consistency_error(
            "capability manifest source digest does not match the current source bytes; \
             the source drifted after the manifest was generated"
                .to_owned(),
        ));
    }
    Ok(())
}

fn bound_source_digest(envelope: &str) -> Result<String, Diagnostic> {
    let value: serde_json::Value = serde_json::from_str(envelope)
        .map_err(|error| consistency_error(format!("envelope is not valid JSON: {error}")))?;
    let Some(digest) = value["payload"]["source"]["sha256"].as_str() else {
        return Err(consistency_error(
            "payload source sha256 must be a string".to_owned(),
        ));
    };
    Ok(digest.to_owned())
}

fn collect_tokens(
    values: Option<&Vec<serde_json::Value>>,
    tokens: &mut BTreeSet<String>,
) -> Result<(), Diagnostic> {
    let Some(values) = values else {
        return Err(consistency_error(
            "payload capability lists must be arrays of strings".to_owned(),
        ));
    };
    for value in values {
        let Some(token) = value.as_str() else {
            return Err(consistency_error(
                "payload capability lists must contain only strings".to_owned(),
            ));
        };
        tokens.insert(token.to_owned());
    }
    Ok(())
}

fn require_vocabulary(token: &str) -> Result<(), Vec<Diagnostic>> {
    if !admitted(token) {
        return Err(vec![vocabulary_error(token)]);
    }
    Ok(())
}

/// Whether the manifest admits `token`. A plugin manifest admits only
/// [`within_vocabulary`].
fn admitted(token: &str) -> bool {
    within_vocabulary(token) || LANGUAGE_EFFECTS.iter().any(|(effect, _)| *effect == token)
}

/// The rows of the language effects among `tokens`.
fn language_effects_json(tokens: &BTreeSet<String>) -> String {
    let rows = LANGUAGE_EFFECTS
        .iter()
        .filter(|(effect, _)| tokens.contains(*effect))
        .map(|(effect, states)| {
            let targets = TARGETS
                .iter()
                .zip(states)
                .map(|(target, state)| format!("\"{target}\":\"{state}\""))
                .collect::<Vec<_>>()
                .join(",");
            format!("{{\"effect\":\"{effect}\",\"targets\":{{{targets}}}}}")
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("[{rows}]")
}

pub(crate) fn within_vocabulary(token: &str) -> bool {
    AMBIENT_DOMAINS.contains(&token)
        || AMBIENT_DOMAINS.iter().any(|domain| {
            token
                .strip_prefix(domain)
                .is_some_and(|rest| rest.starts_with('.'))
        })
}

fn names_domain(token: &str, domain: &str) -> bool {
    token == domain
        || (domain == "filesystem" && crate::filesystem_ops::FILESYSTEM_EFFECTS.contains(&token))
        || token
            .strip_prefix(domain)
            .is_some_and(|rest| rest.starts_with('.'))
}

pub(crate) fn ambient_authority_json(tokens: &BTreeSet<String>) -> String {
    let members = AMBIENT_DOMAINS
        .iter()
        .map(|domain| {
            let state = if tokens.iter().any(|token| names_domain(token, domain)) {
                AMBIENT_DECLARED
            } else {
                AMBIENT_NONE
            };
            format!("\"{domain}\":\"{state}\"")
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("{{{members}}}")
}

fn source_digest(source: &str) -> String {
    domain_digest(SOURCE_DIGEST_DOMAIN, source.as_bytes())
}

fn render(
    path_text: &str,
    revision: &str,
    digest: &str,
    input: &ManifestInput,
    max_bytes: usize,
) -> String {
    let function_entries = input
        .functions
        .iter()
        .map(|entry| {
            let effects = entry
                .effects
                .iter()
                .map(|effect| quote_json(effect))
                .collect::<Vec<_>>();
            bformat!(
                "{{\"stable_id\":{},\"name\":{},\"effects\":[{}]}}",
                quote_json(&entry.stable_id),
                quote_json(&entry.name),
                effects.budgeted_join(","),
            )
        })
        .collect::<Vec<_>>();
    let import_entries = input
        .imports
        .iter()
        .map(|entry| {
            let effects = entry
                .effects
                .iter()
                .map(|effect| quote_json(effect))
                .collect::<Vec<_>>();
            bformat!(
                "{{\"stable_id\":{},\"name\":{},\"interface\":{},\"effects\":[{}]}}",
                quote_json(&entry.stable_id),
                quote_json(&entry.name),
                quote_json(&entry.interface),
                effects.budgeted_join(","),
            )
        })
        .collect::<Vec<_>>();
    let permits = input
        .permits
        .iter()
        .map(|permit| quote_json(permit))
        .collect::<Vec<_>>();
    let mut tokens = BTreeSet::new();
    for permit in &input.permits {
        tokens.insert(permit.clone());
    }
    for entry in &input.functions {
        for effect in &entry.effects {
            tokens.insert(effect.clone());
        }
    }
    for entry in &input.imports {
        for effect in &entry.effects {
            tokens.insert(effect.clone());
        }
    }
    let ambient =
        crate::bounded_output::budgeted_format(format_args!("{}", ambient_authority_json(&tokens)));
    // Absent when empty, so a module without a language effect keeps its bytes.
    let language_effects = match language_effects_json(&tokens) {
        rows if rows == "[]" => String::new(),
        rows => bformat!("\"language_effects\":{rows},"),
    };

    let payload = bformat!(
        "{{\"schema\":\"{}\",\"source\":{{\"path\":{},\"revision\":{},\"sha256\":{}}},\
\"limits\":{{\"max_bytes\":{}}},\
\"module\":{{\"name\":{},\"permits_total\":{},\"functions_total\":{},\"imports_total\":{}}},\
\"module_permits\":[{}],\
\"functions\":[{}],\"imports\":[{}],\
\"ambient_authority\":{},{}\"nonclaims\":[{}]}}",
        SCHEMA,
        quote_json(path_text),
        quote_json(revision),
        quote_json(digest),
        max_bytes,
        quote_json(&input.module_name),
        input.permits.len(),
        input.functions.len(),
        input.imports.len(),
        permits.budgeted_join(","),
        function_entries.budgeted_join(","),
        import_entries.budgeted_join(","),
        ambient,
        language_effects,
        NONCLAIMS_JSON,
    );
    bformat!(
        "{{\"schema\":\"{}\",\"digest\":{},\"bytes\":{},\"payload\":{}}}",
        SCHEMA,
        quote_json(&domain_digest(PAYLOAD_DIGEST_DOMAIN, payload.as_bytes())),
        payload.len(),
        payload,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_reject_out_of_bounds_values() {
        assert!(CapabilityManifestOptions::new(512).is_err());
        assert!(CapabilityManifestOptions::new(graph::MAX_AGENT_CONTEXT_BYTES + 1).is_err());
        assert!(CapabilityManifestOptions::new(graph::MIN_AGENT_CONTEXT_BYTES).is_ok());
        assert_eq!(
            CapabilityManifestOptions::default().max_bytes,
            DEFAULT_MAX_BYTES
        );
    }

    #[test]
    fn vocabulary_membership_is_exact_and_prefix_scoped() {
        assert!(within_vocabulary("network"));
        assert!(within_vocabulary("network.read"));
        assert!(within_vocabulary("filesystem.write"));
        assert!(!within_vocabulary("audit.write"));
        assert!(!within_vocabulary("networking.read"));
        assert!(!within_vocabulary("networkx"));
        assert!(!within_vocabulary(""));
    }

    #[test]
    fn ambient_section_defaults_to_all_none_and_tracks_declarations() {
        let empty = ambient_authority_json(&BTreeSet::new());
        assert_eq!(
            empty,
            "{\"filesystem\":\"none\",\"home\":\"none\",\"network\":\"none\",\
\"process\":\"none\",\"secrets\":\"none\"}"
        );
        let mut tokens = BTreeSet::new();
        tokens.insert("network.read".to_owned());
        tokens.insert("process".to_owned());
        let declared = ambient_authority_json(&tokens);
        assert!(declared.contains("\"network\":\"declared\""));
        assert!(declared.contains("\"process\":\"declared\""));
        assert!(declared.contains("\"home\":\"none\""));
    }

    #[test]
    fn every_effect_of_an_operation_has_one_row_in_bytewise_order() {
        let effects = LANGUAGE_EFFECTS.map(|(effect, _)| effect);
        assert!(effects.windows(2).all(|pair| pair[0] < pair[1]));
        for effect in crate::network_io_ops::NETWORK_EFFECTS
            .iter()
            .chain(&crate::filesystem_ops::FILESYSTEM_EFFECTS)
            .chain(&crate::source_command::EFFECTS)
        {
            assert!(effects.contains(effect), "{effect}");
        }
        assert!(!within_vocabulary("clock.read"));
        assert!(!within_vocabulary("fs.read"));
    }

    #[test]
    fn domain_digest_is_domain_separated() {
        let first = domain_digest(SOURCE_DIGEST_DOMAIN, b"abc");
        let second = domain_digest(PAYLOAD_DIGEST_DOMAIN, b"abc");
        assert_ne!(first, second);
        assert_eq!(first, domain_digest(SOURCE_DIGEST_DOMAIN, b"abc"));
    }

    /// Module permits and function identities are both written in an order
    /// that no canonical rule would choose, and one function's effects are
    /// written out of order too, so every sort the renderer performs is
    /// observable.
    const DISORDERED: &str = r#"module test.capsorder;

permit { process, network.read, filesystem.read }

@id("cap.alpha")
fn alpha(value: i64) -> i64 uses { network.read, filesystem.read } { value }

@id("cap.Zed")
fn zed(value: i64) -> i64 uses { process } { value }

@id("cap.Beta")
fn beta(value: i64) -> i64 { value }

@id("app.main")
fn main() -> i64 { beta(0) }
"#;

    fn write_temp(source: &str) -> crate::test_source::TempSource {
        crate::test_source::TempSource::write(source, "capability-manifest-unit")
    }

    /// The manifest is a canonical inventory: module permits, function
    /// entries, and each entry's effect set are all sorted by bytes, so
    /// source order cannot reach the artifact and repeated generation is
    /// byte-identical. Byte order puts `B` before `Z` before `a`, which no
    /// case-insensitive sort produces.
    #[test]
    fn every_inventory_is_sorted_by_bytes_and_generation_is_byte_identical() {
        let path = write_temp(DISORDERED);
        let options = CapabilityManifestOptions::default();
        let envelope = generate(&path, &options).expect("manifest generates");
        assert_eq!(
            generate(&path, &options).expect("manifest generates"),
            envelope,
            "repeated generation must be byte-identical"
        );
        verify_envelope(&envelope).expect("envelope replays");

        let value: serde_json::Value = serde_json::from_str(&envelope).expect("valid JSON");
        let payload = &value["payload"];
        assert_eq!(
            payload["module_permits"],
            serde_json::json!(["filesystem.read", "network.read", "process"]),
            "module permits are sorted, not left in declaration order"
        );
        let functions = payload["functions"].as_array().expect("functions");
        assert_eq!(
            functions
                .iter()
                .map(|entry| entry["stable_id"].as_str().expect("stable_id"))
                .collect::<Vec<_>>(),
            vec!["app.main", "cap.Beta", "cap.Zed", "cap.alpha"],
            "function entries ascend by stable-id bytes: `app` < `cap.B` < \
`cap.Z` < `cap.a`"
        );
        assert_eq!(
            functions[3]["effects"],
            serde_json::json!(["filesystem.read", "network.read"]),
            "a function's own effect set is sorted, not left in declaration order"
        );
        assert_eq!(
            functions[1]["effects"],
            serde_json::json!([]),
            "an effect-free function is still inventoried, with an empty set"
        );
        assert_eq!(
            payload["module"]["functions_total"], 4,
            "the manifest covers every function, not just the effectful ones"
        );

        let ambient = &payload["ambient_authority"];
        assert_eq!(ambient["filesystem"], AMBIENT_DECLARED);
        assert_eq!(ambient["network"], AMBIENT_DECLARED);
        assert_eq!(ambient["process"], AMBIENT_DECLARED);
        assert_eq!(
            ambient["home"], AMBIENT_NONE,
            "a domain nothing declares stays empty by default"
        );
        assert_eq!(ambient["secrets"], AMBIENT_NONE);
    }

    /// A module that declares no capability at all still produces a complete
    /// manifest whose ambient section is explicitly empty on all five
    /// domains. Silence must be rendered as an assertion of no authority, not
    /// as an omitted section.
    #[test]
    fn a_module_declaring_no_capability_asserts_empty_ambient_authority() {
        let path = write_temp("module test.capnone;\n\nfn main() -> i64 { 0 }\n");
        let envelope =
            generate(&path, &CapabilityManifestOptions::default()).expect("manifest generates");
        verify_envelope(&envelope).expect("envelope replays");

        let value: serde_json::Value = serde_json::from_str(&envelope).expect("valid JSON");
        let payload = &value["payload"];
        assert_eq!(payload["module_permits"], serde_json::json!([]));
        assert_eq!(payload["imports"], serde_json::json!([]));
        assert_eq!(payload["module"]["permits_total"], 0);
        assert_eq!(payload["module"]["imports_total"], 0);
        assert_eq!(
            payload["module"]["functions_total"], 1,
            "an automatic identity is still inventoried"
        );
        assert_eq!(
            payload["ambient_authority"],
            serde_json::json!({
                "filesystem": AMBIENT_NONE,
                "home": AMBIENT_NONE,
                "network": AMBIENT_NONE,
                "process": AMBIENT_NONE,
                "secrets": AMBIENT_NONE,
            }),
            "all five domains are asserted empty rather than left out"
        );
    }
}
