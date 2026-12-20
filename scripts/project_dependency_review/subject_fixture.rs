//! Local fixture helper: print one real Subject-v3 for a source file.
//! Pass a canonical source, a package name and an exact version.
use semaprax::package_lock_v3::{self, Coordinate, DependencyRequirement};
use semaprax::package_report_v2::{self, PackageReportV2Options};
use std::path::Path;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("source path");
    let package = args.next().expect("package name");
    let version = args.next().expect("package version");
    let dependencies = args
        .map(|arg| {
            let (package, range) = arg.split_once('=').expect("dependency package=range");
            DependencyRequirement {
                package: package.to_owned(),
                range: range.to_owned(),
            }
        })
        .collect::<Vec<_>>();
    let report = package_report_v2::generate(Path::new(&path), &PackageReportV2Options::default())
        .expect("checked package report");
    let wire = package_lock_v3::create_subject(
        &Coordinate { package, version },
        &report,
        &dependencies,
        &[],
    )
    .expect("subject-v3 replay");
    print!("{wire}");
}
