//! Admission of an explicitly selected direct local model catalog binding.

use semaprax_harness::decision::Destination;
use semaprax_harness::endpoint::{
    AttemptOwnership, EndpointKind, EndpointPolicy, EndpointRecord, LogicalModel, ModelIdentity,
    Protocol, Target,
};
use semaprax_harness::json::{parse_strict, JsonLimits};

pub(super) fn select(bytes: &[u8], logical: &str) -> Option<(Target, String, String)> {
    if logical.is_empty() || logical.len() > 128 || logical.chars().any(char::is_control) {
        return None;
    }
    let value = parse_strict(
        bytes,
        &JsonLimits {
            max_bytes: 8 * 1024 * 1024,
            max_depth: 16,
            max_nodes: 200_000,
        },
    )
    .ok()?;
    let root = value.as_object()?;
    if root.len() != 3 || root.get("schema")?.as_str()? != "semaprax.harness-endpoints.v1" {
        return None;
    }
    let endpoints = root.get("endpoints")?.as_object()?;
    let bindings = root.get("bindings")?.as_object()?;
    let binding_value = bindings.get(logical)?;
    let binding = LogicalModel::from_json(binding_value)?;
    if binding.to_json() != *binding_value
        || binding.id != logical
        || binding.protocol != Protocol::ChatCompletions
    {
        return None;
    }
    let endpoint_value = endpoints.get(&binding.endpoint_id)?;
    let endpoint = EndpointRecord::from_json(endpoint_value)?;
    // Round-tripping also verifies the serialized catalog digest and prevents
    // permissive optional-field decoders from silently discarding data.
    if endpoint.to_json() != *endpoint_value
        || endpoint.id != binding.endpoint_id
        || endpoint.kind != EndpointKind::Ollama
        || endpoint.probe_model != binding.upstream_model
        || endpoint
            .returned_model
            .as_ref()
            .is_some_and(|id| id != &binding.upstream_model)
        || endpoint.credential_env.is_some()
        || endpoint.disclosed
        || endpoint.ownership != AttemptOwnership::direct()
        || endpoint
            .destinations
            .iter()
            .any(|d| *d != Destination::Local)
        || binding.destination != Destination::Local
    {
        return None;
    }
    let target = Target::parse(&endpoint.url).ok()?;
    if target.host != "127.0.0.1"
        || target.port == 0
        || !target.base.is_empty()
        || endpoint.url != target.origin()
    {
        return None;
    }
    let mut matches = endpoint
        .models
        .iter()
        .filter(|m| m.name == binding.upstream_model);
    let model = matches.next()?;
    if matches.next().is_some()
        || model.remote_host.is_some()
        || model.name.is_empty()
        || model.name.len() > 256
        || !model
            .name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
        || model
            .name
            .to_ascii_lowercase()
            .split([':', '-', '/'])
            .any(|s| s == "cloud")
    {
        return None;
    }
    let ModelIdentity::Digest(digest) = &model.identity else {
        return None;
    };
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    // Recreate the adoption binding, including the observed identity, catalog,
    // destination, protocol verdict, capabilities and attempt ownership.
    let expected = LogicalModel::bind(
        logical,
        &endpoint,
        &binding.upstream_model,
        Protocol::ChatCompletions,
        EndpointPolicy {
            local_only: true,
            strict_one_attempt: true,
        },
        binding.strength_rank,
    )
    .ok()?;
    if expected != binding || !binding.revalidate(Some(&endpoint)).is_valid() {
        return None;
    }
    Some((target, binding.upstream_model, digest.clone()))
}
