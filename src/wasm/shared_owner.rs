//! Ordinary Core-Wasm shared-owner consumer closure for OPT #746.
//!
//! [Owned Bytes partition](../../docs/OWNED-BYTE-PARTITION-V1.md) requires a
//! distinct authenticated Core-Wasm handle domain whose consumers close over
//! every reachable Bytes operation before any producer is admitted. Ordinary
//! Core-Wasm Bytes are host-owned tokens behind the frozen two-word carrier
//! `((0x80000000 | token) << 32) | extent`, so the domain lives host-side:
//! `shared_owner/registry.mjs` owns backing, range, generation, invocation
//! and issuer authority in fixed typed tables, and `shared_owner/host.mjs`
//! routes every implemented ordinary consumer through it. The guest never
//! receives a pointer, offset or header, and no consumer classifies a carrier
//! by probing memory.
//!
//! This module decides, from a module's actual import section and one
//! selected owning host, whether every import is a lease-aware consumer of
//! that host or carries no Bytes authority. A joined host takes its payload
//! consumers from the private host and reads, allocates and drops every
//! payload through the private host's hooks. Any other crossing (public owned
//! envelopes, providers, collections, the remaining String toolkit, legacy
//! scalar Vec/Box, and imports another host serves) refuses by name before a
//! lease could reach it. Producer admission is closed: [`admit_producer`]
//! refuses until the cross-backend source/HIR join supplies a validated
//! `bytes_partition` selection, and no `env` import issues a lease. Neither
//! the closure receipt nor the private fused lease proof grants that
//! authority.
#![cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "selected only after the cross-backend bytes_partition join"
    )
)]

/// Private authority domain; distinct from every public token table.
pub(in crate::wasm) const DOMAIN: &str = "semaprax.private.wasm-shared-byte-owner.v1";
/// Private guest encoding; normalized at the paired source entry only.
pub(in crate::wasm) const PARTITION_GUEST_STATUS_BASE: u32 = 0x7000;
/// Partition status domain and codes, in refusal precedence order.
pub(in crate::wasm) const PARTITION_STATUS_DOMAIN: &str =
    crate::construction_fusion::partition::operation::STATUS_DOMAIN;
pub(in crate::wasm) const PARTITION_STATUS_CODES: [(&str, u32); 4] = [
    (
        "width_zero",
        crate::construction_fusion::partition::operation::STATUS_CODES[0],
    ),
    (
        "extent_overflow",
        crate::construction_fusion::partition::operation::STATUS_CODES[1],
    ),
    (
        "extent_mismatch",
        crate::construction_fusion::partition::operation::STATUS_CODES[2],
    ),
    (
        "metadata_capacity",
        crate::construction_fusion::partition::operation::STATUS_CODES[3],
    ),
];
/// Authenticated lease registry: backings, ranges, generations, issuer.
pub(in crate::wasm) const REGISTRY_SOURCE: &str = include_str!("shared_owner/registry.mjs");
/// Private strict host composing the registry into ordinary consumers.
pub(in crate::wasm) const HOST_SOURCE: &str = include_str!("shared_owner/host.mjs");
/// The only namespace the ordinary emitter uses for these consumers.
const NAMESPACE: &str = "env";

/// The owning host a module would be instantiated against.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::wasm) enum Host {
    /// `shared_owner/host.mjs` alone.
    PrivateOrdinary,
    /// The private owned-leaf Vec host
    /// (`tests/owned_data/owned_leaf_vec/host.js`) in its `shared-owner`
    /// mode: it takes [`PAYLOAD_CONSUMERS`] from the private host, and its
    /// own record/leaf Vec, iterator, sort and String-toolkit consumers read,
    /// allocate and drop every payload through the private host's hooks. It
    /// is a private test host, not a public adapter.
    OwnedLeafVecFixture,
}

/// Ordinary `env` consumers the private host resolves through the registry.
/// Each accepts a whole owner or a live lease, and rejects anything else.
pub(in crate::wasm) const LEASE_AWARE: &[&str] = &[
    "spx_bytes_zeroed",
    "spx_bytes_copy",
    "spx_bytes_get",
    "spx_bytes_as_slice",
    "spx_bytes_drop",
    "spx_bytes_set",
    "spx_bytes_set5",
    "spx_bytes_set1_or5",
    "spx_bytes_set1_or6_or48",
    "spx_string_from_utf8_v1",
    "spx_string_from_str_v2",
    "spx_string_concat_v1",
    "spx_string_from_char_v1",
    "spx_string_from_i64_v1",
    "spx_string_from_usize_v1",
    "spx_string_len_chars_v1",
    "spx_string_starts_with_v1",
    "spx_string_contains_v1",
    "spx_string_compare_v2",
    "spx_box_new_v2",
    "spx_box_get_v2",
    "spx_box_into_inner_v2",
    "spx_box_drop_v2",
    "spx_vec_with_capacity_v2",
    "spx_vec_push_v2",
    "spx_vec_len_v2",
    "spx_vec_capacity_v2",
    "spx_vec_get_v2",
    "spx_vec_drop_v2",
    "spx_vec_reserve_exact_v2",
    "spx_vec_set_v2",
    "spx_vec_clear_v2",
    "spx_iter_bytes_into_v2",
    "spx_iter_bytes_next_v2",
    "spx_iter_bytes_drop_v2",
];

/// The private host's payload consumers a joined host takes unchanged. Vec
/// and iterator authorities stay with the host that owns the Vec table.
pub(in crate::wasm) const PAYLOAD_CONSUMERS: &[&str] = &[
    "spx_bytes_zeroed",
    "spx_bytes_copy",
    "spx_bytes_get",
    "spx_bytes_as_slice",
    "spx_bytes_drop",
    "spx_bytes_set",
    "spx_bytes_set5",
    "spx_bytes_set1_or5",
    "spx_bytes_set1_or6_or48",
    "spx_string_from_utf8_v1",
    "spx_string_from_str_v2",
    "spx_string_len_chars_v1",
    "spx_string_starts_with_v1",
    "spx_string_contains_v1",
    "spx_string_compare_v2",
    "spx_box_new_v2",
    "spx_box_get_v2",
    "spx_box_into_inner_v2",
    "spx_box_drop_v2",
];

/// Consumers the owned-leaf Vec host implements itself in `shared-owner`
/// mode, with every payload read, allocation and drop on the private hooks.
pub(in crate::wasm) const LEAF_FIXTURE_JOINED: &[&str] = &[
    "spx_vec_with_capacity_v2",
    "spx_vec_push_v2",
    "spx_vec_record_push_v2",
    "spx_vec_len_v2",
    "spx_vec_capacity_v2",
    "spx_vec_get_v2",
    "spx_vec_drop_v2",
    "spx_vec_reserve_exact_v2",
    "spx_vec_set_v2",
    "spx_vec_clear_v2",
    "spx_vec_sort_v3",
    "spx_vec_sort_by_v1",
    "spx_vec_leaf_new_v1",
    "spx_vec_leaf_field_read_v1",
    "spx_vec_leaf_push_v1",
    "spx_vec_leaf_clone_at_v1",
    "spx_vec_leaf_replace_v1",
    "spx_vec_leaf_reserve_v1",
    "spx_vec_leaf_sort_v1",
    "spx_vec_leaf_into_iter_v1",
    "spx_vec_leaf_iter_next_v1",
    "spx_vec_leaf_iter_drop_v1",
    "spx_iter_record_into_v3",
    "spx_iter_record_next_v3",
    "spx_iter_record_drop_v3",
    "spx_string_concat_v1",
    "spx_string_from_char_v1",
    "spx_string_from_i64_v1",
    "spx_string_from_usize_v1",
];

/// Imports that never receive or return a Bytes carrier.
const CARRIER_FREE: &[&str] = &[
    "spx_add",
    "spx_sub",
    "spx_mul",
    "spx_div",
    "spx_rem",
    "spx_neg",
    "spx_contract_fail",
];

/// Named crossings a lease must not reach until their owner joins the domain.
/// Prefix entries end in `_`.
const REFUSED: &[(&str, Crossing)] = &[
    ("spx_owned_", Crossing::PublicOwnedEnvelope),
    ("spx_status_record", Crossing::PublicOwnedEnvelope),
    ("spx_semantic_", Crossing::PublicOwnedEnvelope),
    ("spx_pg_", Crossing::Provider),
    ("spx_file_", Crossing::Provider),
    ("spx_filesystem_", Crossing::Provider),
    ("spx_https_", Crossing::Provider),
    ("spx_network_", Crossing::Provider),
    ("spx_process_", Crossing::Provider),
    ("spx_command_", Crossing::Provider),
    ("spx_output_write_v1", Crossing::Provider),
    ("spx_environment_", Crossing::Provider),
    ("spx_arg_utf8_v1", Crossing::Provider),
    ("spx_args_len_v1", Crossing::Provider),
    ("spx_clock_read_v1", Crossing::Provider),
    ("spx_env_len_v1", Crossing::Provider),
    ("spx_env_name_utf8_v1", Crossing::Provider),
    ("spx_env_value_utf8_v1", Crossing::Provider),
    ("spx_host_random_bytes_v1", Crossing::Provider),
    ("spx_host_uuid_v4_v1", Crossing::Provider),
    ("spx_stdin_read_v1", Crossing::Provider),
    ("spx_stdin_stream_chunk_v1", Crossing::Provider),
    ("spx_stdin_stream_drop_v1", Crossing::Provider),
    ("spx_stdin_stream_eof_v1", Crossing::Provider),
    ("spx_stdin_stream_next_v1", Crossing::Provider),
    ("spx_stdin_stream_open_v1", Crossing::Provider),
    ("spx_print_i64_v1", Crossing::Provider),
    ("spx_print_literal_v1", Crossing::Provider),
    ("spx_collection_", Crossing::Collection),
    ("spx_format_step_v1", Crossing::Format),
    ("spx_string_", Crossing::StringToolkit),
    ("spx_box_new", Crossing::LegacyBox),
    ("spx_box_get", Crossing::LegacyBox),
    ("spx_box_into_inner", Crossing::LegacyBox),
    ("spx_box_drop", Crossing::LegacyBox),
    ("spx_vec_", Crossing::LegacyVec),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::wasm) enum Crossing {
    /// Public owned-handle envelope; needs the copy-out/provider-drop bridge.
    PublicOwnedEnvelope,
    /// Host provider boundary; needs an owning snapshot contract.
    Provider,
    /// Map/Set arena copies keys and values outside this domain.
    Collection,
    /// Literal format worker owns its own allocation-failure lane.
    Format,
    /// String toolkit operations no selected host routes through the hooks.
    StringToolkit,
    /// Legacy scalar Box v1 imports are not served by a lease-aware host.
    LegacyBox,
    /// Legacy scalar-only Vec imports are not served by a lease-aware host.
    LegacyVec,
    /// A lease-aware consumer of another host; the selected host does not
    /// serve it, so mixing the two Vec tables is refused.
    OtherHost,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::wasm) enum Refusal {
    /// The module bytes do not parse as one Core-Wasm module.
    Malformed,
    /// A non-function import cannot be authenticated as a consumer.
    NotFunction(String),
    /// A known name with a different carrier calling convention.
    Signature(String),
    /// An import outside the ordinary namespace.
    Namespace(String),
    /// A named crossing a lease must not reach.
    Crossing(String, Crossing),
    /// An import no list classifies; unknown never defaults to admission.
    Unknown(String),
    /// The partition producer is not admitted on Core-Wasm.
    ProducerClosed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::wasm) enum Disposition {
    LeaseAware,
    CarrierFree,
}

fn served(host: Host, name: &str) -> bool {
    match host {
        Host::PrivateOrdinary => LEASE_AWARE.contains(&name),
        Host::OwnedLeafVecFixture => {
            PAYLOAD_CONSUMERS.contains(&name) || LEAF_FIXTURE_JOINED.contains(&name)
        }
    }
}

pub(in crate::wasm) fn classify(
    host: Host,
    module: &str,
    name: &str,
) -> Result<Disposition, Refusal> {
    if module != NAMESPACE {
        return Err(Refusal::Namespace(format!("{module}.{name}")));
    }
    if served(host, name) {
        return Ok(Disposition::LeaseAware);
    }
    if CARRIER_FREE.contains(&name) {
        return Ok(Disposition::CarrierFree);
    }
    if [Host::PrivateOrdinary, Host::OwnedLeafVecFixture]
        .into_iter()
        .any(|other| served(other, name))
    {
        return Err(Refusal::Crossing(name.to_owned(), Crossing::OtherHost));
    }
    for (pattern, crossing) in REFUSED {
        let matched = if pattern.ends_with('_') {
            name.starts_with(pattern)
        } else {
            name == *pattern
        };
        if matched {
            return Err(Refusal::Crossing(name.to_owned(), *crossing));
        }
    }
    Err(Refusal::Unknown(name.to_owned()))
}

/// Receipt that every import of one exact module is closed over the domain
/// for one owning host. It is proof data about that module's imports only;
/// it grants no producer, source or public-adapter authority.
#[derive(Debug, Eq, PartialEq)]
pub(in crate::wasm) struct Closure {
    pub(in crate::wasm) host: Host,
    // Exact module bytes, held privately; import names are not a module receipt.
    module: Box<[u8]>,
    pub(in crate::wasm) lease_aware: Vec<String>,
    pub(in crate::wasm) carrier_free: Vec<String>,
}

/// Classifies the actual import section in order and refuses at the first
/// import outside the closure of `host`.
pub(in crate::wasm) fn consumer_closure(module: &[u8], host: Host) -> Result<Closure, Refusal> {
    closure_impl(module, host, false)
}

fn closure_impl(module: &[u8], host: Host, partition: bool) -> Result<Closure, Refusal> {
    // Components also validate, but are not this ordinary Core-Wasm boundary.
    if module.get(..8) != Some(b"\0asm\x01\0\0\0".as_slice()) {
        return Err(Refusal::Malformed);
    }
    wasmparser::Validator::new()
        .validate_all(module)
        .map_err(|_| Refusal::Malformed)?;
    let mut types = Vec::new();
    let mut closure = Closure {
        host,
        module: module.into(),
        lease_aware: Vec::new(),
        carrier_free: Vec::new(),
    };
    for payload in wasmparser::Parser::new(0).parse_all(module) {
        let payload = payload.map_err(|_| Refusal::Malformed)?;
        if let wasmparser::Payload::TypeSection(section) = payload {
            for ty in section.into_iter_err_on_gc_types() {
                types.push(ty.map_err(|_| Refusal::Malformed)?);
            }
        } else if let wasmparser::Payload::ImportSection(section) = payload {
            for import in section.into_imports() {
                let import = import.map_err(|_| Refusal::Malformed)?;
                let wasmparser::TypeRef::Func(index) = import.ty else {
                    return Err(Refusal::NotFunction(format!(
                        "{}.{}",
                        import.module, import.name
                    )));
                };
                let disposition = if partition
                    && host == Host::PrivateOrdinary
                    && import.module == NAMESPACE
                    && import.name == "spx_bytes_partition"
                {
                    Disposition::LeaseAware
                } else {
                    classify(host, import.module, import.name)?
                };
                let ty = types.get(index as usize).ok_or(Refusal::Malformed)?;
                if !signatures::matches(import.name, ty) {
                    return Err(Refusal::Signature(import.name.to_owned()));
                }
                match disposition {
                    Disposition::LeaseAware => closure.lease_aware.push(import.name.to_owned()),
                    Disposition::CarrierFree => closure.carrier_free.push(import.name.to_owned()),
                }
            }
        }
    }
    Ok(closure)
}

/// Producer admission stays closed until the cross-backend join. A closure
/// receipt is necessary, never sufficient.
pub(in crate::wasm) fn admit_producer(_closure: &Closure) -> Result<(), Refusal> {
    Err(Refusal::ProducerClosed)
}

#[cfg(test)]
mod tests;

pub(in crate::wasm) mod partition;
mod signatures;
