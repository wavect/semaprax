//! The runnable reference-service host for the existing service scaffold.
//!
//! This module wires the scaffold's checked service decisions (the
//! `service` template / `examples/task-service-project`) to physical
//! adapters the host operator explicitly grants. It reuses the
//! repository's existing machinery and adds no new authority:
//!
//! - configuration intent is decoded by the existing closed service-config
//!   and adapter-request decoders
//!   ([`semaprax::project::derive_service_host_adapter_request_v1`]); decoded
//!   intent never mints authority, and fixture-mode intent is refused here
//!   (fixture mode stays on the existing `semaprax run` / `semaprax test`
//!   path, which this host never invokes);
//! - per-request decisions are evaluated from the operator-loaded,
//!   authenticated project revision through
//!   [`semaprax::project::ProjectRevision::evaluate_service_decision_v1`];
//! - persistence commits canonical snapshots through the existing durable
//!   checkpoint store under a host-held directory;
//! - outbound delivery runs through R17's
//!   [`deliver_http_durable`](crate::outbound_delivery_store::service_invocation::deliver_http_durable)
//!   with the existing TLS client path;
//! - HTTP serving is loopback-only over the existing
//!   [`TcpNetworkProvider`](semaprax::network_provider::TcpNetworkProvider),
//!   plaintext by default; TLS serving is available but only opt-in, and
//!   only from operator-held certificate/key material named on the command
//!   line (`--tls-certificate-secret`/`--tls-private-key-secret`, resolved
//!   through [`secrets::resolve_tls`]) -- configuration intent alone never
//!   mints it.
//!
//! The host accepts the explicit `snapshot` state profile, or `sqlite` when
//! the operator also grants a database through [`sqlite_store`], and either the
//! signed `semaprax-json-events` telemetry profile or the distinct
//! `otlp-http-json` OTLP/HTTP JSON-Protobuf logs profile. `postgresql` is
//! refused during configuration decoding; telemetry is a canonical HTTPS POST
//! to the granted origin's fixed `/v1/events` or `/v1/logs` route. No hosted, public, or
//! production support is claimed -- TLS
//! serving included: it is loopback and test/local evidence only, and this
//! host never chains more than the one leaf certificate it holds. Only the
//! decisions whose signatures the frozen public-invocation vocabulary
//! admits are invoked; the remaining scaffold decisions keep their existing
//! fixture-mode coverage.

pub mod bundle;
pub mod decisions;
pub mod delivery;
pub mod json;
pub mod mapping;
pub mod secrets;
pub mod serve;
pub mod sqlite_store;
pub mod state;

/// The content digest addressing canonical bytes: `sha256:` plus lowercase
/// hex. Shared by state snapshots, delivery evidence, and run bundles so
/// all three address content identically.
pub(crate) fn content_digest(bytes: &[u8]) -> String {
    use sha2::Digest;
    let mut hasher = sha2::Sha256::new();
    hasher.update(bytes);
    format!("sha256:{}", crate::hex::hex(&hasher.finalize()))
}

/// A minimal temporary held-directory guard for module tests. The durable
/// store's own fixture is private to its module, so these tests own one.
#[cfg(test)]
pub(crate) mod test_support {
    use semaprax_native_rust_interop_platform::HeldDirectory;

    pub(crate) use crate::test_temp_dir::TempDir;

    impl TempDir {
        pub(crate) fn hold(label: &str) -> (Self, HeldDirectory) {
            let directory = Self::new_canonical(label);
            let held = semaprax_native_rust_interop_platform::hold_directory(directory.path())
                .expect("hold test directory");
            (directory, held)
        }
    }
}
