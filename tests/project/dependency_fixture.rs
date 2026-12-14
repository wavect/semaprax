//! Real package reports and lock subjects shared by dependency CLI and runtime tests.
use crate::image_project::ProjectFixture;
use semaprax::package_lock_v3::{self, Coordinate, DependencyRequirement};
use semaprax::package_report_v2::{self, PackageReportV2Options};
use serde_json::Value;
use std::path::Path;

pub(super) fn report(spx: impl AsRef<Path>) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(spx);
    package_report_v2::generate(&path, &PackageReportV2Options::default())
        .unwrap_or_else(|error| panic!("report for {}: {error:?}", path.display()))
}

pub(super) fn subject(
    package: &str,
    version: &str,
    report: &str,
    dependencies: &[(&str, &str)],
) -> String {
    package_lock_v3::create_subject(
        &Coordinate {
            package: package.to_owned(),
            version: version.to_owned(),
        },
        report,
        &dependencies
            .iter()
            .map(|(package, range)| DependencyRequirement {
                package: (*package).to_owned(),
                range: (*range).to_owned(),
            })
            .collect::<Vec<_>>(),
        &[],
    )
    .unwrap_or_else(|error| panic!("subject {package}@{version}: {error:?}"))
}

pub(super) fn digest_hex(subject: &str) -> String {
    let envelope: Value = serde_json::from_str(subject).unwrap();
    envelope["digest"]
        .as_str()
        .unwrap()
        .strip_prefix("sha256:")
        .unwrap()
        .to_owned()
}

fn canonical(source: &str, path: &Path) -> String {
    let parsed = semaprax::parse(source, path).unwrap();
    let formatted = semaprax::format::canonical(&parsed);
    assert_eq!(
        semaprax::format::canonical(&semaprax::parse(&formatted, path).unwrap()),
        formatted
    );
    formatted
}

pub(super) fn project(
    label: &str,
    package: &str,
    subject_path: &str,
    dependency: &str,
    manifest: &str,
    modules: &[(&str, &str)],
) -> ProjectFixture {
    let fixture = ProjectFixture::new(label);
    let root = fixture.path();
    std::fs::create_dir(root.join("vendor")).unwrap();
    let path = root.join("dependency.spx");
    std::fs::write(&path, canonical(dependency, &path)).unwrap();
    let envelope = subject(package, "1.0.0", &report(&path), &[]);
    std::fs::write(root.join(subject_path), envelope).unwrap();
    for &(relative, source) in modules {
        let path = root.join(relative);
        std::fs::write(&path, canonical(source, &path)).unwrap();
    }
    std::fs::write(fixture.manifest(), manifest).unwrap();
    fixture
}
