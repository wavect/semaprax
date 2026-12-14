//! Report v2 inputs shared across package protocols.
use crate::temp_source::write_named;
use semaprax::package_lock_v2::{self, Coordinate};
use semaprax::package_report_v2::{self, PackageReportV2Options};
use semaprax::package_resolver::{Requirement, ResolutionInput};
use std::path::Path;

pub(super) fn report(package: &str) -> String {
    report_from_source(
        package,
        &format!("module {package};\n@id(\"{package}.main\")\nfn main() -> i64 {{ 42 }}\n"),
    )
}

pub(super) fn report_from_source(package: &str, source: &str) -> String {
    let path = write_named(&format!("{package}.spx"), source);
    let report = generate(&path);
    path.close().expect("remove report fixture");
    report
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

pub(super) fn coordinate(package: &str, version: &str) -> Coordinate {
    Coordinate {
        package: package.to_owned(),
        version: version.to_owned(),
    }
}

pub(super) fn subject(
    report: &str,
    package: &str,
    version: &str,
    dependencies: &[Coordinate],
    capabilities: &[&str],
) -> String {
    let capabilities = capabilities
        .iter()
        .map(|value| (*value).to_owned())
        .collect::<Vec<_>>();
    package_lock_v2::create_subject(
        &coordinate(package, version),
        report,
        dependencies,
        &capabilities,
    )
    .expect("canonical subject")
}

pub(super) fn input(
    requirements: &[(&str, &str)],
    subjects: Vec<String>,
    target: &str,
    allowed_capabilities: &[&str],
) -> ResolutionInput {
    ResolutionInput {
        requirements: requirements
            .iter()
            .map(|(package, range)| Requirement {
                package: (*package).to_owned(),
                range: (*range).to_owned(),
            })
            .collect(),
        subjects,
        target: target.to_owned(),
        allowed_capabilities: allowed_capabilities
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
    }
}
