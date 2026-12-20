//! Local fixture helper: print one real Subject-v3 for a source file.
//! Pass a canonical source, a package name and an exact version.
use semaprax::package_lock_v3::{self, Coordinate};
use semaprax::package_report_v2::{self, PackageReportV2Options};
use std::path::Path;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("source path");
    let package = args.next().expect("package name");
    let version = args.next().expect("package version");
    assert!(
        args.next().is_none(),
        "usage: subject_fixture <source.spx> <package> <version>"
    );
    let report = package_report_v2::generate(Path::new(&path), &PackageReportV2Options::default())
        .expect("checked package report");
    let wire = package_lock_v3::create_subject(&Coordinate { package, version }, &report, &[], &[])
        .expect("subject-v3 replay");
    print!("{wire}");
}
