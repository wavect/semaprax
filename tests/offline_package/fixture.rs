//! Report v2 inputs shared across package protocols.
use crate::temp_source::write_named;
use semaprax::package_report_v2::{self, PackageReportV2Options};
use std::path::Path;

pub(super) fn report(package: &str) -> String {
    report_from_source(
        package,
        &format!("module {package};\n@id(\"{package}.main\")\nfn main() -> i64 {{ 42 }}\n"),
    )
}

pub(super) fn report_from_source(package: &str, source: &str) -> String {
    let path = write_named(&format!("{package}.spx"), source);
    generate(&path)
}

// Keep interface files available for tests that exercise subsequent deletion.
pub(super) fn report_in(root: &Path, name: &str, source: &str) -> String {
    let path = root.join(name);
    std::fs::write(&path, source).expect("write report fixture");
    generate(&path)
}

fn generate(path: &Path) -> String {
    package_report_v2::generate(path, &PackageReportV2Options::default())
        .expect("source-authenticated Report v2")
}
