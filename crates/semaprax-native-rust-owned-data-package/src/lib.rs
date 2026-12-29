//! Dependency-inverted packaging authority for the owned-data Rust SDK.
//!
//! This crate deliberately knows neither SEMAPRAX HIR nor Project paths. Its
//! input is one bounded root-authenticated provider and the canonical public
//! descriptor. It independently replays the descriptor and provider integrity
//! binding, renders the exact safe package, holds explicit tools, and owns the
//! single no-clobber publish. Provider semantics remain the root compiler's
//! responsibility: this lower crate has neither HIR nor codegen authority.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use semaprax_native_rust_interop_platform::{current_native_host_target, NativeHostTarget};
use sha2::{Digest, Sha256};

mod build_script;
mod descriptor;
mod flat_descriptor;
mod flat_render;
mod nested_descriptor;
mod nested_render;
mod opaque_owner;
mod owned_ffi_runtime;
pub use opaque_owner::{
    build_opaque_owner_package, OpaqueOwnerPackageBundle, OpaqueOwnerPackagePlan,
    OPAQUE_OWNER_PACKAGE_SCHEMA,
};
mod project_publication;
mod publication;
mod render;

#[doc(hidden)]
pub use project_publication::{NewProjectAuthority, NewProjectAuthorityError};

pub use descriptor::{Descriptor, ParameterKind, ResultKind};

pub const NATIVE_RUST_OWNED_DATA_SDK_SCHEMA: &str = "semaprax.native-rust-owned-data-sdk.v1";
pub const NATIVE_RUST_OWNED_UTF8_SDK_SCHEMA: &str = "semaprax.native-rust-owned-utf8-sdk.v1";
pub const NATIVE_RUST_NESTED_OWNED_RECORD_SDK_SCHEMA: &str =
    "semaprax.native-rust-nested-owned-record-sdk.v1";
pub const PUBLIC_OWNED_DATA_API_SCHEMA: &str = "semaprax.public-owned-data-api.v1";
pub const PUBLIC_OWNED_DATA_PROJECT_SCHEMA: &str = "semaprax.project.v8";
pub const PUBLIC_OWNED_UTF8_API_SCHEMA: &str = "semaprax.public-owned-utf8-api.v1";
pub const PUBLIC_OWNED_UTF8_PROJECT_SCHEMA: &str = "semaprax.project.v10";
pub const PUBLIC_NESTED_OWNED_RECORD_API_SCHEMA: &str =
    "semaprax.public-nested-owned-record-api.v1";
pub const PUBLIC_NESTED_OWNED_RECORD_PROJECT_SCHEMA: &str = "semaprax.project.v11";
pub const OWNED_CRATE_NAME: &str = "semaprax-generated-native-rust-owned-data-sdk";
pub const OWNED_CRATE_VERSION: &str = "0.1.0";
pub const MAX_DESCRIPTOR_BYTES: usize = 1024 * 1024;
pub const MAX_PROVIDER_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_ARCHIVE_BYTES: usize = 8 * 1024 * 1024;

const DESCRIPTOR_DIGEST_DOMAIN: &[u8] = b"semaprax.public-owned-data-api.digest.v1\0";
const UTF8_DESCRIPTOR_DIGEST_DOMAIN: &[u8] = b"semaprax.public-owned-utf8-api.digest.v1\0";
const FLAT_DESCRIPTOR_DIGEST_DOMAIN: &[u8] = b"semaprax.public-flat-owned-record-api.digest.v1\0";
const NESTED_DESCRIPTOR_DIGEST_DOMAIN: &[u8] =
    b"semaprax.public-nested-owned-record-api.digest.v1\0";
const MANIFEST_DIGEST_DOMAIN: &[u8] = b"semaprax.native-rust-owned-data-sdk.manifest.v1\0";
const UTF8_MANIFEST_DIGEST_DOMAIN: &[u8] = b"semaprax.native-rust-owned-utf8-sdk.manifest.v1\0";
const NESTED_MANIFEST_DIGEST_DOMAIN: &[u8] =
    b"semaprax.native-rust-nested-owned-record-sdk.manifest.v1\0";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostTarget {
    X86_64LinuxGnu,
    Aarch64LinuxGnu,
    X86_64Darwin,
    Aarch64Darwin,
    X86_64WindowsMsvc,
}

impl HostTarget {
    pub const fn current() -> Option<Self> {
        Self::from_native_host_target(current_native_host_target())
    }

    const fn from_native_host_target(target: Option<NativeHostTarget>) -> Option<Self> {
        match target {
            Some(NativeHostTarget::X86_64LinuxGnu) => Some(Self::X86_64LinuxGnu),
            Some(NativeHostTarget::Aarch64LinuxGnu) => Some(Self::Aarch64LinuxGnu),
            Some(NativeHostTarget::X86_64Darwin) => Some(Self::X86_64Darwin),
            Some(NativeHostTarget::Aarch64Darwin) => Some(Self::Aarch64Darwin),
            Some(NativeHostTarget::X86_64WindowsMsvc) => Some(Self::X86_64WindowsMsvc),
            Some(NativeHostTarget::Aarch64WindowsMsvc) | None => None,
        }
    }

    pub const fn triple(self) -> &'static str {
        match self {
            Self::X86_64LinuxGnu => "x86_64-unknown-linux-gnu",
            Self::Aarch64LinuxGnu => "aarch64-unknown-linux-gnu",
            Self::X86_64Darwin => "x86_64-apple-darwin",
            Self::Aarch64Darwin => "aarch64-apple-darwin",
            Self::X86_64WindowsMsvc => "x86_64-pc-windows-msvc",
        }
    }

    pub const fn archive_name(self) -> &'static str {
        match self {
            Self::X86_64WindowsMsvc => "semaprax_native_rust_owned_data_sdk.lib",
            _ => "libsemaprax_native_rust_owned_data_sdk.a",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackagePlan {
    descriptor: Vec<u8>,
    descriptor_digest: String,
    selected_exports: Vec<String>,
    provider_c: Vec<u8>,
    provider_sha256: String,
    mode: PackageMode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageMode {
    StandaloneEvidence,
    StandaloneUtf8Evidence,
    ProjectV8,
    ProjectV9FlatRecord,
    ProjectV10OwnedUtf8,
    ProjectV11NestedRecord,
}

pub fn build_nested_record_and_publish(
    plan: PackagePlan,
    output: &Path,
) -> Result<PackageBundle, PackageError> {
    if plan.mode != PackageMode::ProjectV11NestedRecord {
        return Err(PackageError::descriptor());
    }
    let target = HostTarget::current().ok_or_else(PackageError::tool)?;
    if plan.provider_c.is_empty()
        || plan.provider_c.len() > MAX_PROVIDER_BYTES
        || raw_sha256(&plan.provider_c) != plan.provider_sha256
        || !provider_binds_descriptor(&plan.provider_c, &plan.descriptor_digest)
    {
        return Err(PackageError::provider());
    }
    descriptor::validate_input(&plan.descriptor)?;
    if nested_descriptor_digest(&plan.descriptor) != plan.descriptor_digest {
        return Err(PackageError::provider());
    }
    let descriptor = nested_descriptor::replay(
        &plan.descriptor,
        &plan.descriptor_digest,
        &plan.selected_exports,
    )?;
    let sources = nested_render::render_sources(&descriptor, target);
    let publication = publication::PublicationAuthority::new(output)?;
    let tools = publication::HeldTools::from_environment()?;
    let archive = publication::build_archive(&plan.provider_c, target, &publication, &tools)?;
    let archive_name = target.archive_name();
    let manifest = nested_render::render_manifest(
        target,
        &plan.descriptor,
        &plan.descriptor_digest,
        archive_name,
        &plan.provider_sha256,
        [
            ("Cargo.toml", sources.cargo_toml.as_bytes()),
            ("build.rs", sources.build_rs.as_bytes()),
            ("lib.rs", sources.lib_rs.as_bytes()),
            ("owned_data_ffi.rs", sources.ffi_rs.as_bytes()),
            (archive_name, archive.as_slice()),
            ("descriptor.json", &plan.descriptor),
        ],
    );
    nested_render::verify_manifest(manifest.as_bytes(), &manifest)?;
    let manifest_name = "semaprax.native-rust-nested-owned-record-sdk.json";
    let files = [
        ("Cargo.toml", sources.cargo_toml.as_bytes()),
        ("build.rs", sources.build_rs.as_bytes()),
        ("lib.rs", sources.lib_rs.as_bytes()),
        ("owned_data_ffi.rs", sources.ffi_rs.as_bytes()),
        (archive_name, archive.as_slice()),
        ("descriptor.json", plan.descriptor.as_slice()),
        (manifest_name, manifest.as_bytes()),
    ];
    let published = publication::publish_package(&publication, files)?;
    publication::verify_published(&publication, &published, files)?;
    Ok(PackageBundle {
        output_directory: output.to_path_buf(),
        manifest_path: output.join(manifest_name),
        manifest_digest: domain_digest(NESTED_MANIFEST_DIGEST_DOMAIN, manifest.as_bytes()),
        descriptor_digest: plan.descriptor_digest,
        target_triple: target.triple().to_owned(),
    })
}

pub fn build_flat_record_and_publish(
    plan: PackagePlan,
    output: &Path,
) -> Result<PackageBundle, PackageError> {
    if plan.mode != PackageMode::ProjectV9FlatRecord {
        return Err(PackageError::descriptor());
    }
    let target = HostTarget::current().ok_or_else(PackageError::tool)?;
    if plan.provider_c.is_empty()
        || plan.provider_c.len() > MAX_PROVIDER_BYTES
        || raw_sha256(&plan.provider_c) != plan.provider_sha256
        || !provider_binds_descriptor(&plan.provider_c, &plan.descriptor_digest)
    {
        return Err(PackageError::provider());
    }
    descriptor::validate_input(&plan.descriptor)?;
    if flat_descriptor_digest(&plan.descriptor) != plan.descriptor_digest {
        return Err(PackageError::provider());
    }
    let descriptor = flat_descriptor::replay(
        &plan.descriptor,
        &plan.descriptor_digest,
        &plan.selected_exports,
    )?;
    let sources = flat_render::render_sources(&descriptor, target);
    let publication = publication::PublicationAuthority::new(output)?;
    let tools = publication::HeldTools::from_environment()?;
    let archive = publication::build_archive(&plan.provider_c, target, &publication, &tools)?;
    let archive_name = target.archive_name();
    let manifest = flat_render::render_manifest(
        target,
        &plan.descriptor,
        &plan.descriptor_digest,
        archive_name,
        &plan.provider_sha256,
        [
            ("Cargo.toml", sources.cargo_toml.as_bytes()),
            ("build.rs", sources.build_rs.as_bytes()),
            ("lib.rs", sources.lib_rs.as_bytes()),
            ("owned_data_ffi.rs", sources.ffi_rs.as_bytes()),
            (archive_name, archive.as_slice()),
            ("descriptor.json", &plan.descriptor),
        ],
    );
    flat_render::verify_manifest(manifest.as_bytes(), &manifest)?;
    let files = [
        ("Cargo.toml", sources.cargo_toml.as_bytes()),
        ("build.rs", sources.build_rs.as_bytes()),
        ("lib.rs", sources.lib_rs.as_bytes()),
        ("owned_data_ffi.rs", sources.ffi_rs.as_bytes()),
        (archive_name, archive.as_slice()),
        ("descriptor.json", plan.descriptor.as_slice()),
        (
            "semaprax.native-rust-owned-data-sdk.json",
            manifest.as_bytes(),
        ),
    ];
    let published = publication::publish_package(&publication, files)?;
    publication::verify_published(&publication, &published, files)?;
    Ok(PackageBundle {
        output_directory: output.to_path_buf(),
        manifest_path: output.join("semaprax.native-rust-owned-data-sdk.json"),
        manifest_digest: domain_digest(MANIFEST_DIGEST_DOMAIN, manifest.as_bytes()),
        descriptor_digest: plan.descriptor_digest,
        target_triple: target.triple().to_owned(),
    })
}

impl PackagePlan {
    pub fn new(
        descriptor: Vec<u8>,
        descriptor_digest: String,
        selected_exports: Vec<String>,
        provider_c: Vec<u8>,
        provider_sha256: String,
        mode: PackageMode,
    ) -> Self {
        Self {
            descriptor,
            descriptor_digest,
            selected_exports,
            provider_c,
            provider_sha256,
            mode,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageBundle {
    output_directory: PathBuf,
    manifest_path: PathBuf,
    manifest_digest: String,
    descriptor_digest: String,
    target_triple: String,
}

impl PackageBundle {
    pub fn output_directory(&self) -> &Path {
        &self.output_directory
    }

    pub fn manifest_path(&self) -> &Path {
        &self.manifest_path
    }

    pub fn manifest_digest(&self) -> &str {
        &self.manifest_digest
    }

    pub fn descriptor_digest(&self) -> &str {
        &self.descriptor_digest
    }

    pub fn crate_name(&self) -> &'static str {
        OWNED_CRATE_NAME
    }

    pub fn target_triple(&self) -> &str {
        &self.target_triple
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageErrorKind {
    Descriptor,
    Provider,
    ToolConfiguration,
    Publication,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PackageError {
    kind: PackageErrorKind,
    detail: Option<&'static str>,
}

impl PackageError {
    pub const fn kind(self) -> PackageErrorKind {
        self.kind
    }

    pub const fn detail(self) -> Option<&'static str> {
        self.detail
    }

    const fn descriptor() -> Self {
        Self {
            kind: PackageErrorKind::Descriptor,
            detail: None,
        }
    }

    const fn provider() -> Self {
        Self {
            kind: PackageErrorKind::Provider,
            detail: None,
        }
    }

    const fn tool() -> Self {
        Self {
            kind: PackageErrorKind::ToolConfiguration,
            detail: None,
        }
    }

    const fn publication() -> Self {
        Self {
            kind: PackageErrorKind::Publication,
            detail: None,
        }
    }

    const fn publication_detail(detail: &'static str) -> Self {
        Self {
            kind: PackageErrorKind::Publication,
            detail: Some(detail),
        }
    }
}

pub fn provider_sha256(bytes: &[u8]) -> String {
    raw_sha256(bytes)
}

/// Replay the standalone descriptor and return each stable ID and exact Rust
/// method signature in descriptor order. This does not authenticate a provider
/// or require a native target, build tools or publication authority.
pub fn preview_standalone_signatures(
    descriptor: &[u8],
    digest: &str,
    selected: &[String],
) -> Result<Vec<(String, String)>, PackageError> {
    preview_signatures(
        descriptor,
        digest,
        selected,
        PackageMode::StandaloneEvidence,
    )
}

/// Replay a standalone v10 UTF-8 descriptor without invoking the native tools.
/// Returns the same stable IDs and method declarations as the safe package.
pub fn preview_standalone_utf8_signatures(
    descriptor: &[u8],
    digest: &str,
    selected: &[String],
) -> Result<Vec<(String, String)>, PackageError> {
    preview_signatures(
        descriptor,
        digest,
        selected,
        PackageMode::StandaloneUtf8Evidence,
    )
}

fn preview_signatures(
    descriptor: &[u8],
    digest: &str,
    selected: &[String],
    mode: PackageMode,
) -> Result<Vec<(String, String)>, PackageError> {
    let descriptor = descriptor::replay(descriptor, digest, selected)?;
    if !mode_accepts_descriptor(mode, descriptor.schema) {
        return Err(PackageError::descriptor());
    }
    Ok(descriptor
        .exports
        .into_iter()
        .map(|export| {
            let mut signature = String::new();
            render::render_signature(&mut signature, &export);
            (export.stable_id, signature)
        })
        .collect())
}

/// The source CLI uses a descriptor-bound provider even for standalone
/// evidence. Reject missing or ambiguous bindings before acquiring tools.
pub fn build_bound_standalone(
    plan: PackagePlan,
    output: &Path,
) -> Result<PackageBundle, PackageError> {
    if !matches!(
        plan.mode,
        PackageMode::StandaloneEvidence | PackageMode::StandaloneUtf8Evidence
    ) || plan.provider_c.len() > MAX_PROVIDER_BYTES
        || !provider_binds_descriptor(&plan.provider_c, &plan.descriptor_digest)
    {
        return Err(PackageError::provider());
    }
    build_impl(plan, output, true)
}

pub fn build_and_publish(plan: PackagePlan, output: &Path) -> Result<PackageBundle, PackageError> {
    build_impl(plan, output, false)
}

fn build_impl(
    plan: PackagePlan,
    output: &Path,
    bound_standalone: bool,
) -> Result<PackageBundle, PackageError> {
    let target = HostTarget::current().ok_or_else(PackageError::tool)?;
    if plan.provider_c.is_empty()
        || plan.provider_c.len() > MAX_PROVIDER_BYTES
        || raw_sha256(&plan.provider_c) != plan.provider_sha256
        || (render::descriptor_bound(plan.mode)
            && !provider_binds_descriptor(&plan.provider_c, &plan.descriptor_digest))
    {
        return Err(PackageError::provider());
    }
    if descriptor_digest_for_bytes(&plan.descriptor).as_deref() != Some(&plan.descriptor_digest) {
        return Err(PackageError::descriptor());
    }
    let descriptor = descriptor::replay(
        &plan.descriptor,
        &plan.descriptor_digest,
        &plan.selected_exports,
    )?;
    if !mode_accepts_descriptor(plan.mode, descriptor.schema) {
        return Err(PackageError::descriptor());
    }
    // Bound v8 and legacy v8 share the manifest and FFI profile. Only the
    // explicit bound entry point opts v8 standalone into the newer safe API.
    let sources = if bound_standalone {
        render::render_bound_sources(&descriptor, target, plan.mode)
    } else {
        render::render_sources(&descriptor, target, plan.mode)
    };
    let publication = publication::PublicationAuthority::new(output)?;

    // Tool/environment authority is frozen before any stage or artifact is
    // created. There is no PATH fallback and no post-effect environment read.
    let tools = publication::HeldTools::from_environment()?;
    let archive = publication::build_archive(&plan.provider_c, target, &publication, &tools)?;
    let archive_name = target.archive_name();
    let manifest = render::render_manifest(
        target,
        &plan.descriptor,
        &plan.descriptor_digest,
        archive_name,
        plan.mode,
        &plan.provider_sha256,
        [
            ("Cargo.toml", sources.cargo_toml.as_bytes()),
            ("build.rs", sources.build_rs.as_bytes()),
            ("lib.rs", sources.lib_rs.as_bytes()),
            ("owned_data_ffi.rs", sources.ffi_rs.as_bytes()),
            (archive_name, archive.as_slice()),
            ("descriptor.json", &plan.descriptor),
        ],
    );
    render::verify_manifest(
        manifest.as_bytes(),
        target,
        &plan.descriptor,
        &plan.descriptor_digest,
        archive_name,
        plan.mode,
        &plan.provider_sha256,
        [
            ("Cargo.toml", sources.cargo_toml.as_bytes()),
            ("build.rs", sources.build_rs.as_bytes()),
            ("lib.rs", sources.lib_rs.as_bytes()),
            ("owned_data_ffi.rs", sources.ffi_rs.as_bytes()),
            (archive_name, archive.as_slice()),
            ("descriptor.json", &plan.descriptor),
        ],
    )?;
    let manifest_name = manifest_name(plan.mode);
    let files = [
        ("Cargo.toml", sources.cargo_toml.as_bytes()),
        ("build.rs", sources.build_rs.as_bytes()),
        ("lib.rs", sources.lib_rs.as_bytes()),
        ("owned_data_ffi.rs", sources.ffi_rs.as_bytes()),
        (archive_name, archive.as_slice()),
        ("descriptor.json", plan.descriptor.as_slice()),
        (manifest_name, manifest.as_bytes()),
    ];
    let published = publication::publish_package(&publication, files)?;
    publication::verify_published(&publication, &published, files)?;
    Ok(PackageBundle {
        output_directory: output.to_path_buf(),
        manifest_path: output.join(manifest_name),
        manifest_digest: domain_digest(manifest_digest_domain(plan.mode), manifest.as_bytes()),
        descriptor_digest: plan.descriptor_digest,
        target_triple: target.triple().to_owned(),
    })
}

fn raw_sha256(bytes: &[u8]) -> String {
    format!("sha256:{:x}", LowerHex(Sha256::digest(bytes)))
}

fn domain_digest(domain: &[u8], bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(domain);
    hasher.update(bytes);
    format!("sha256:{:x}", LowerHex(hasher.finalize()))
}

fn descriptor_digest(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(DESCRIPTOR_DIGEST_DOMAIN);
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
    format!("sha256:{:x}", LowerHex(hasher.finalize()))
}

fn utf8_descriptor_digest(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(UTF8_DESCRIPTOR_DIGEST_DOMAIN);
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
    format!("sha256:{:x}", LowerHex(hasher.finalize()))
}

fn descriptor_digest_for_schema(schema: &str, bytes: &[u8]) -> Option<String> {
    match schema {
        PUBLIC_OWNED_DATA_API_SCHEMA => Some(descriptor_digest(bytes)),
        PUBLIC_OWNED_UTF8_API_SCHEMA => Some(utf8_descriptor_digest(bytes)),
        _ => None,
    }
}

fn descriptor_digest_for_bytes(bytes: &[u8]) -> Option<String> {
    descriptor::validate_input(bytes).ok()?;
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    descriptor_digest_for_schema(value.get("schema")?.as_str()?, bytes)
}

const fn manifest_name(mode: PackageMode) -> &'static str {
    match mode {
        PackageMode::StandaloneUtf8Evidence | PackageMode::ProjectV10OwnedUtf8 => {
            "semaprax.native-rust-owned-utf8-sdk.json"
        }
        _ => "semaprax.native-rust-owned-data-sdk.json",
    }
}

fn mode_accepts_descriptor(mode: PackageMode, schema: &str) -> bool {
    match mode {
        PackageMode::StandaloneEvidence | PackageMode::ProjectV8 => {
            schema == PUBLIC_OWNED_DATA_API_SCHEMA
        }
        PackageMode::StandaloneUtf8Evidence | PackageMode::ProjectV10OwnedUtf8 => {
            schema == PUBLIC_OWNED_UTF8_API_SCHEMA
        }
        PackageMode::ProjectV9FlatRecord | PackageMode::ProjectV11NestedRecord => false,
    }
}

const fn manifest_digest_domain(mode: PackageMode) -> &'static [u8] {
    match mode {
        PackageMode::StandaloneUtf8Evidence | PackageMode::ProjectV10OwnedUtf8 => {
            UTF8_MANIFEST_DIGEST_DOMAIN
        }
        PackageMode::ProjectV11NestedRecord => NESTED_MANIFEST_DIGEST_DOMAIN,
        _ => MANIFEST_DIGEST_DOMAIN,
    }
}

#[cfg(test)]
std::thread_local! {
    static FLAT_DESCRIPTOR_HASH_WORK: std::cell::Cell<Option<(usize, usize)>> = const {
        std::cell::Cell::new(None)
    };
}

fn flat_descriptor_digest(bytes: &[u8]) -> String {
    #[cfg(test)]
    FLAT_DESCRIPTOR_HASH_WORK.with(|work| {
        if let Some((calls, length)) = work.get() {
            work.set(Some((calls + 1, length + bytes.len())));
        }
    });
    let mut hasher = Sha256::new();
    hasher.update(FLAT_DESCRIPTOR_DIGEST_DOMAIN);
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
    format!("sha256:{:x}", LowerHex(hasher.finalize()))
}

fn nested_descriptor_digest(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(NESTED_DESCRIPTOR_DIGEST_DOMAIN);
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
    format!("sha256:{:x}", LowerHex(hasher.finalize()))
}

fn provider_binds_descriptor(provider: &[u8], descriptor_digest: &str) -> bool {
    let Ok(provider) = std::str::from_utf8(provider) else {
        return false;
    };
    const PREFIX: &str = "#define SPX_OWNED_DATA_DESCRIPTOR_DIGEST_V1 ";
    let mut bindings = provider.lines().filter(|line| line.starts_with(PREFIX));
    let Some(binding) = bindings.next() else {
        return false;
    };
    bindings.next().is_none()
        && binding
            .strip_prefix(PREFIX)
            .and_then(|value| value.strip_prefix('"'))
            .and_then(|value| value.strip_suffix('"'))
            == Some(descriptor_digest)
}

struct LowerHex<T>(T);

impl<T: AsRef<[u8]>> std::fmt::LowerHex for LowerHex<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for byte in self.0.as_ref() {
            write!(formatter, "{byte:02x}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/support/temp_dir.rs"]
mod test_temp_dir;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod descriptor_input_tests;

#[cfg(test)]
mod host_target_tests;
