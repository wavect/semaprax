pub(super) use crate::fixture::{coordinate, input, report, report_from_source, subject};
pub(super) use crate::report_support::{domain_digest, payload, sha256_hex as sha256};
pub(super) use crate::wire::{assert_ordered, remint};
pub(super) use semaprax::package_compatibility::{self, CompatibilityInput, CompatibilityOptions};
pub(super) use semaprax::package_lock_v2::{self, LockOptions};
pub(super) use semaprax::package_report::{self, PackageReportOptions};
pub(super) use semaprax::package_resolver::{
    self, Requirement, ResolutionInput, ResolutionOptions, MAX_ALLOWED_CAPABILITIES, MAX_DECISIONS,
    MAX_DEPTH, MAX_EDGES, MAX_JSON_DEPTH, MAX_OUTPUT_BYTES, MAX_RENDER_BYTES, MAX_REQUIREMENTS,
    MAX_SELECTED_PACKAGES, MAX_SUBJECTS, MAX_SUBJECT_BYTES, MAX_TOTAL_SUBJECT_BYTES,
    MAX_VERSIONS_PER_PACKAGE, MAX_WORK_UNITS,
};
use sha2::{Digest as _, Sha256};
pub(super) use std::path::Path;

pub(super) fn unavailable_report(package: &str) -> String {
    report_from_source(
        package,
        &format!("module {package};\nfn main() -> i64 {{ 42 }}\n"),
    )
}

pub(super) fn unproven_native_report(package: &str) -> String {
    report_from_source(
        package,
        &format!(
            "module {package};\n\
             @id(\"{package}.token\")\n\
             resource Token {{ @id(\"{package}.token.drop\") drop trivial; }}\n\
             @id(\"{package}.identity\")\n\
             fn identity(value: own Token) -> Token {{ value }}\n\
             @id(\"{package}.main\")\n\
             fn main() -> i64 {{ 0 }}\n"
        ),
    )
}

pub(super) fn generate(input: &ResolutionInput) -> String {
    package_resolver::generate(input, &ResolutionOptions::default()).expect("resolution evidence")
}

pub(super) fn error_code(input: &ResolutionInput) -> String {
    package_resolver::generate(input, &ResolutionOptions::default())
        .expect_err("resolution must reject")[0]
        .code
        .to_owned()
}

pub(super) fn catalog_digest(subjects: &[&str]) -> String {
    const DOMAIN: &[u8] = b"semaprax.offline-package-resolution-catalog.v1\0";
    let mut hasher = Sha256::new();
    hasher.update(DOMAIN);
    hasher.update((subjects.len() as u64).to_le_bytes());
    for subject in subjects {
        hasher.update((subject.len() as u64).to_le_bytes());
        hasher.update(subject.as_bytes());
    }
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(hasher.finalize())
    )
}

pub(super) fn between<'a>(wire: &'a str, start: &str, end: &str) -> &'a str {
    let offset = wire.rfind(start).expect("start marker") + start.len();
    let finish = wire[offset..]
        .find(end)
        .map(|value| offset + value)
        .expect("end marker");
    &wire[offset..finish]
}
