use crate::fixture::report_from_source as report;
use crate::report_support::payload as evidence_payload;

use semaprax::package_build_v2::{
    self, LinkedOfflinePackageBuild, LinkedOfflinePackageBuildOptions, MAX_ARTIFACT_BYTES,
    MAX_EVIDENCE_BYTES,
};
use semaprax::package_lock_v2::Coordinate;
use semaprax::package_resolver::{self, ResolutionInput, ResolutionOptions};
use semaprax::package_source_capsule::{self, PackageSource, SourceCapsuleOptions};
use sha2::{Digest as _, Sha256};

const ROOT: &str = "app.main";
const PROVIDER: &str = "lib.math";

struct Fixture {
    sources: Vec<PackageSource>,
    resolution: String,
    input: ResolutionInput,
    capsule_options: SourceCapsuleOptions,
    capsule: String,
    build_options: LinkedOfflinePackageBuildOptions,
    build: LinkedOfflinePackageBuild,
}

fn fixture(provider_value: i64) -> Fixture {
    let provider_source = format!(
        "module {PROVIDER};\n\n@id(\"lib.math.answer\")\nfn answer() -> i64\n{{\n    {provider_value}\n}}\n"
    );
    let provider_interface_source = format!(
        "module {PROVIDER};\n\n@id(\"lib.math.answer\")\nfn main() -> i64\n{{\n    {provider_value}\n}}\n"
    );
    let mut root_source = format!(
        "module {ROOT};\nuse function @id(\"lib.math.answer\") from {PROVIDER} as answer;\n\n"
    );
    // Report v2 is interface evidence, not executable dependency source. Keep
    // its independently target-projectable subject free of workspace imports;
    // the capsule must authenticate the source-only implementation below by
    // exact typed interface equality before linking it.
    let mut root_interface_source = format!("module {ROOT};\n\n");
    let mut exports = Vec::new();
    for index in 0..31 {
        let id = format!("app.main.f{index:02}");
        root_source.push_str(&format!(
            "@id(\"{id}\")\nfn f{index:02}() -> i64\n{{\n    answer() + {index}\n}}\n\n"
        ));
        let interface_name = if index == 0 {
            "main".to_owned()
        } else {
            format!("f{index:02}")
        };
        root_interface_source.push_str(&format!(
            "@id(\"{id}\")\nfn {interface_name}() -> i64\n{{\n    {index}\n}}\n\n"
        ));
        exports.push(id);
    }
    root_source.push_str("@id(\"app.main.run\")\nfn run() -> i64\n{\n    answer()\n}\n");
    root_interface_source.push_str("@id(\"app.main.run\")\nfn run() -> i64\n{\n    0\n}\n");
    exports.push("app.main.run".to_owned());

    linked_fixture(
        source(ROOT, &root_interface_source, root_source),
        source(PROVIDER, &provider_interface_source, provider_source),
        exports,
    )
}

fn source(package: &str, interface: &str, source: String) -> PackageSource {
    PackageSource {
        package: package.to_owned(),
        report: report(package, interface),
        source,
    }
}

fn linked_fixture(root: PackageSource, provider: PackageSource, exports: Vec<String>) -> Fixture {
    let root_package = root.package.clone();
    let provider_subject =
        crate::fixture::subject(&provider.report, &provider.package, "1.0.0", &[], &[]);
    let root_subject = crate::fixture::subject(
        &root.report,
        &root_package,
        "1.0.0",
        &[coordinate(&provider.package)],
        &[],
    );
    let input = crate::fixture::input(
        &[(&root_package, "=1.0.0")],
        vec![root_subject, provider_subject],
        "wasm32",
        &[],
    );
    let resolution_options = ResolutionOptions::default();
    let resolution = package_resolver::generate(&input, &resolution_options)
        .expect("two-package resolver evidence");
    let selected = package_resolver::verify(&resolution, &input, &resolution_options)
        .expect("two-package resolver replay");
    let mut available = vec![root, provider];
    let sources = selected
        .packages
        .iter()
        .map(|coordinate| {
            let index = available
                .iter()
                .position(|source| source.package == coordinate.package)
                .expect("selected package source");
            available.swap_remove(index)
        })
        .collect::<Vec<_>>();
    assert!(available.is_empty(), "resolution omitted a package");
    let capsule_options = SourceCapsuleOptions {
        root_package: root_package.clone(),
        max_bytes: package_source_capsule::MAX_OUTPUT_BYTES,
    };
    let capsule = package_source_capsule::generate(
        &sources,
        &resolution,
        &input,
        &resolution_options,
        &capsule_options,
    )
    .expect("two-package source capsule");
    let build_options = LinkedOfflinePackageBuildOptions {
        root_package,
        exports,
        max_artifact_bytes: MAX_ARTIFACT_BYTES,
        max_evidence_bytes: MAX_EVIDENCE_BYTES,
    };
    let build = package_build_v2::generate(
        &capsule,
        &sources,
        &resolution,
        &input,
        &resolution_options,
        &capsule_options,
        &build_options,
    )
    .expect("linked package build");
    Fixture {
        sources,
        resolution,
        input,
        capsule_options,
        capsule,
        build_options,
        build,
    }
}

#[test]
fn real_two_package_capsule_generates_and_independently_replays() {
    let fixture = fixture(41);
    assert!(!fixture.sources[0].source.contains("fn main("));
    let verified = verify(&fixture.build, &fixture).expect("exact linked build replay");
    assert_eq!(verified.root_package, ROOT);
    assert_eq!(
        verified.packages,
        vec![coordinate(ROOT), coordinate(PROVIDER)]
    );
    assert_eq!(verified.capsule_digest.len(), 71);
    assert_eq!(verified.artifact_bytes, artifact_bytes(&fixture.build));
    assert!(fixture
        .build
        .manifest_json
        .contains("\"stable_id\":\"app.main.f15\""));
}

#[test]
fn frozen_v2_rejects_internal_vec_runtime_imports() {
    let mut fixture = fixture(41);
    let source = r#"module lib.math;

@id("lib.math.answer")
fn answer() -> i64
{
    let mut values = vec_with_capacity<i64>(2usize);
    values = vec_push<i64>(values, 20);
    values = vec_push<i64>(values, 21);
    vec_get<i64>(values, 0usize) + vec_get<i64>(values, 1usize)
}
"#;
    let parsed = semaprax::parse(source, "linked-package-internal-vec.spx").unwrap();
    let canonical = semaprax::format::canonical(&parsed);
    fixture
        .sources
        .iter_mut()
        .find(|source| source.package == PROVIDER)
        .expect("provider source")
        .source = canonical;
    fixture.capsule = package_source_capsule::generate(
        &fixture.sources,
        &fixture.resolution,
        &fixture.input,
        &ResolutionOptions::default(),
        &fixture.capsule_options,
    )
    .expect("Vec remains private behind the authenticated scalar package interface");
    let errors = package_build_v2::generate(
        &fixture.capsule,
        &fixture.sources,
        &fixture.resolution,
        &fixture.input,
        &ResolutionOptions::default(),
        &fixture.capsule_options,
        &fixture.build_options,
    )
    .expect_err("frozen Build v2 must not gain Vec runtime imports");
    assert_eq!(errors[0].code, "SPX-PB604");
}

#[test]
fn capsule_source_and_resolver_cross_pairs_fail_closed() {
    let first = fixture(41);
    let second = fixture(42);
    assert_eq!(verify(&second.build, &first).unwrap_err().code, "SPX-PB607");

    let mut crossed_sources = first.sources.clone();
    crossed_sources[0].source.push('\n');
    let error = package_build_v2::verify(
        &first.build,
        &first.capsule,
        &crossed_sources,
        &first.resolution,
        &first.input,
        &ResolutionOptions::default(),
        &first.capsule_options,
        &first.build_options,
    )
    .unwrap_err();
    assert!(matches!(
        error.code,
        "SPX-PB602" | "SPX-PB603" | "SPX-PB607"
    ));
}

#[test]
fn module_and_canonical_wire_mutations_are_rejected() {
    let fixture = fixture(41);
    let mut module = copied_build(&fixture.build);
    module.module_wasm.push(0);
    assert_eq!(verify(&module, &fixture).unwrap_err().code, "SPX-PB607");

    let mut manifest = copied_build(&fixture.build);
    manifest.manifest_json.insert(1, ' ');
    assert_eq!(verify(&manifest, &fixture).unwrap_err().code, "SPX-PB606");

    let mut evidence = copied_build(&fixture.build);
    evidence.evidence_json.push('\n');
    assert_eq!(verify(&evidence, &fixture).unwrap_err().code, "SPX-PB606");

    let mut reminted = copied_build(&fixture.build);
    let changed = mutate_decimal_member(evidence_payload(&reminted.evidence_json), "wasm_bytes");
    reminted.evidence_json = remint_evidence(&changed);
    assert_eq!(verify(&reminted, &fixture).unwrap_err().code, "SPX-PB607");
}

#[test]
fn artifact_and_evidence_limits_reach_exact_replayable_fixed_points() {
    let fixture = fixture(41);
    let (artifact_options, artifact_build) = converge(&fixture, true);
    assert_eq!(
        artifact_bytes(&artifact_build),
        artifact_options.max_artifact_bytes
    );
    verify_with_options(&artifact_build, &fixture, &artifact_options)
        .expect("exact artifact fixed point");
    let too_small = LinkedOfflinePackageBuildOptions {
        max_artifact_bytes: artifact_options.max_artifact_bytes - 1,
        ..artifact_options
    };
    assert_eq!(generate_error(&fixture, &too_small), "SPX-PB605");

    let (evidence_options, evidence_build) = converge(&fixture, false);
    assert_eq!(
        evidence_build.evidence_json.len(),
        evidence_options.max_evidence_bytes
    );
    verify_with_options(&evidence_build, &fixture, &evidence_options)
        .expect("exact evidence fixed point");
    let too_small = LinkedOfflinePackageBuildOptions {
        max_evidence_bytes: evidence_options.max_evidence_bytes - 1,
        ..evidence_options
    };
    assert_eq!(generate_error(&fixture, &too_small), "SPX-PB605");
}

#[test]
fn provider_exports_and_out_of_range_limits_are_rejected() {
    let fixture = fixture(41);
    let provider = LinkedOfflinePackageBuildOptions {
        exports: vec!["lib.math.answer".to_owned()],
        ..fixture.build_options.clone()
    };
    assert_eq!(generate_error(&fixture, &provider), "SPX-PB604");
    for options in [
        LinkedOfflinePackageBuildOptions {
            max_artifact_bytes: 4095,
            ..fixture.build_options.clone()
        },
        LinkedOfflinePackageBuildOptions {
            max_evidence_bytes: MAX_EVIDENCE_BYTES + 1,
            ..fixture.build_options.clone()
        },
    ] {
        assert_eq!(generate_error(&fixture, &options), "SPX-PB601");
    }
}

/// The linked lane admits the same Copy-scalar surface end to end: the
/// package-source interface report, the source capsule's typed interface
/// equality, the workspace scalar linker, and the emitted scalar ABI manifest
/// all describe one widened surface. This is the only path on which
/// `verify_scalar_interface_for_package_source` runs.
#[test]
fn linked_lane_admits_the_widened_copy_scalar_surface() {
    const PROV: &str = "widen.prov";
    const ROOT_PACKAGE: &str = "widen.linked";

    // The provider stays `i64` so its interface projection can carry the
    // required `fn main() -> i64` entry; the widened surface is the root's
    // exported ABI, which is what the linked lane must admit.
    let provider_source =
        format!("module {PROV};\n\n@id(\"widen.prov.count\")\nfn count() -> i64\n{{\n    41\n}}\n");
    let provider_interface_source =
        format!("module {PROV};\n\n@id(\"widen.prov.count\")\nfn main() -> i64\n{{\n    41\n}}\n");
    let root_source = format!(
        "module {ROOT_PACKAGE};\nuse function @id(\"widen.prov.count\") from {PROV} as count;\n\n@id(\"widen.linked.char\")\nfn pick_char(value: char) -> char\n{{\n    value\n}}\n\n@id(\"widen.linked.mixed\")\nfn mixed(flag: bool, small: u8, medium: i32) -> f32\n{{\n    0.5f32\n}}\n\n@id(\"widen.linked.scaled\")\nfn scaled(value: i32) -> i64\n{{\n    count()\n}}\n\n@id(\"widen.linked.main\")\nfn main() -> i64\n{{\n    0\n}}\n"
    );
    let root_interface_source = format!(
        "module {ROOT_PACKAGE};\n\n@id(\"widen.linked.char\")\nfn pick_char(value: char) -> char\n{{\n    value\n}}\n\n@id(\"widen.linked.mixed\")\nfn mixed(flag: bool, small: u8, medium: i32) -> f32\n{{\n    0.5f32\n}}\n\n@id(\"widen.linked.scaled\")\nfn scaled(value: i32) -> i64\n{{\n    0\n}}\n\n@id(\"widen.linked.main\")\nfn main() -> i64\n{{\n    0\n}}\n"
    );

    let fixture = linked_fixture(
        source(ROOT_PACKAGE, &root_interface_source, root_source),
        source(PROV, &provider_interface_source, provider_source),
        vec![
            "widen.linked.char".to_owned(),
            "widen.linked.mixed".to_owned(),
            "widen.linked.scaled".to_owned(),
        ],
    );
    let build = &fixture.build;
    assert!(build
        .manifest_json
        .contains("\"parameters\":[\"char\"],\"result\":\"char\""));
    assert!(build
        .manifest_json
        .contains("\"parameters\":[\"bool\",\"u8\",\"i32\"],\"result\":\"f32\""));
    assert!(build
        .manifest_json
        .contains("\"parameters\":[\"i32\"],\"result\":\"i64\""));

    verify(build, &fixture).expect("widened linked build replays exactly");
}

fn coordinate(package: &str) -> Coordinate {
    crate::fixture::coordinate(package, "1.0.0")
}

fn copied_build(build: &LinkedOfflinePackageBuild) -> LinkedOfflinePackageBuild {
    LinkedOfflinePackageBuild {
        module_wasm: build.module_wasm.clone(),
        manifest_json: build.manifest_json.clone(),
        evidence_json: build.evidence_json.clone(),
    }
}

fn artifact_bytes(build: &LinkedOfflinePackageBuild) -> usize {
    build.module_wasm.len() + build.manifest_json.len() + build.evidence_json.len()
}

fn mutate_decimal_member(wire: &str, member: &str) -> String {
    let marker = format!("\"{member}\":");
    let start = wire.rfind(&marker).expect("numeric member") + marker.len();
    let end = wire[start..]
        .find(|character: char| !character.is_ascii_digit())
        .map(|offset| start + offset)
        .expect("numeric member terminator");
    let mut bytes = wire.as_bytes()[start..end].to_vec();
    let last = bytes.last_mut().expect("non-empty decimal");
    *last = if *last == b'9' { b'8' } else { *last + 1 };
    format!(
        "{}{}{}",
        &wire[..start],
        String::from_utf8(bytes).expect("ASCII decimal"),
        &wire[end..]
    )
}

fn remint_evidence(payload: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"semaprax.offline-linked-scalar-wasm-package-build-evidence.v2\0");
    digest.update(payload.as_bytes());
    format!(
        "{{\"schema\":\"{}\",\"digest\":\"sha256:{:x}\",\"bytes\":{},\"payload\":{payload}}}",
        package_build_v2::EVIDENCE_SCHEMA,
        semaprax::digest_hex::LowerHex(digest.finalize()),
        payload.len()
    )
}

fn verify(
    build: &LinkedOfflinePackageBuild,
    fixture: &Fixture,
) -> Result<
    package_build_v2::VerifiedLinkedOfflinePackageBuild,
    Box<semaprax::diagnostic::Diagnostic>,
> {
    verify_with_options(build, fixture, &fixture.build_options)
}

fn verify_with_options(
    build: &LinkedOfflinePackageBuild,
    fixture: &Fixture,
    options: &LinkedOfflinePackageBuildOptions,
) -> Result<
    package_build_v2::VerifiedLinkedOfflinePackageBuild,
    Box<semaprax::diagnostic::Diagnostic>,
> {
    package_build_v2::verify(
        build,
        &fixture.capsule,
        &fixture.sources,
        &fixture.resolution,
        &fixture.input,
        &ResolutionOptions::default(),
        &fixture.capsule_options,
        options,
    )
    .map_err(Box::new)
}

fn generate_error(fixture: &Fixture, options: &LinkedOfflinePackageBuildOptions) -> &'static str {
    package_build_v2::generate(
        &fixture.capsule,
        &fixture.sources,
        &fixture.resolution,
        &fixture.input,
        &ResolutionOptions::default(),
        &fixture.capsule_options,
        options,
    )
    .expect_err("linked build must reject")[0]
        .code
}

fn converge(
    fixture: &Fixture,
    artifact: bool,
) -> (LinkedOfflinePackageBuildOptions, LinkedOfflinePackageBuild) {
    let mut options = fixture.build_options.clone();
    for _ in 0..32 {
        let build = package_build_v2::generate(
            &fixture.capsule,
            &fixture.sources,
            &fixture.resolution,
            &fixture.input,
            &ResolutionOptions::default(),
            &fixture.capsule_options,
            &options,
        )
        .expect("fixed-point probe");
        let used = if artifact {
            artifact_bytes(&build)
        } else {
            build.evidence_json.len()
        };
        let current = if artifact {
            options.max_artifact_bytes
        } else {
            options.max_evidence_bytes
        };
        if used == current {
            return (options, build);
        }
        if artifact {
            options.max_artifact_bytes = used;
        } else {
            options.max_evidence_bytes = used;
        }
    }
    panic!("linked build byte accounting did not converge")
}
