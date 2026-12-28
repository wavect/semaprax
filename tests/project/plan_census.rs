//! Diagnostic observation of the three checked-in Project checks. The Catalog23
//! and ShiftSim15 codec owners build different sources and remain separate gates.
use semaprax::project::{with_authenticated_project_reporting, ProjectManifest};
use semaprax::workflow_profile::plan_comparison::{Binding, Build, Capture, Site};
use sha2::{Digest, Sha256};
use std::path::Path;

#[path = "../support/rust_sources.rs"]
mod rust_sources;

// Frame the manifest and its ordered path/content pairs, including on refusal.
// The workflow pins bundled dependencies and the compiler by checkout revision.
fn fixture_digest(root: &Path) -> [u8; 32] {
    let source = std::fs::read_to_string(root.join("semaprax.toml")).unwrap();
    let manifest = ProjectManifest::parse(&source).unwrap();
    let mut digest = Sha256::new();
    let mut append = |bytes: &[u8]| {
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    };
    append(source.as_bytes());
    for path in manifest.sources() {
        append(path.as_bytes());
        append(&std::fs::read(root.join(path)).unwrap());
    }
    digest.finalize().into()
}

// Include zero sites explicitly. A packet admission does not imply the
// following physical operation completed, especially on a refusing prefix.
const SITES: &[Site] = &[
    Site::OwnerAdmitted,
    Site::PairPrepared,
    Site::Round,
    Site::PairScopeAdmitted,
    Site::MatchAdmitted,
    Site::StepAdmitted,
    Site::LoadAdmitted,
    Site::EmptySegment,
    Site::TailAdmitted,
    Site::LeftHead,
    Site::RightHead,
    Site::LeftTailSome,
    Site::RightTailSome,
    Site::LeftExhausted,
    Site::RightExhausted,
    Site::TerminalCompared,
    Site::LeftPrepareAdmitted,
    Site::RightPrepareAdmitted,
    Site::LeftResetCompleted,
    Site::RightResetCompleted,
    Site::IdentityDetectorAdmitted,
    Site::IdentityReplayAdmitted,
    Site::IdentityHit,
    Site::IdentityObservation,
    Site::IdentityWork,
    Site::IdentityCapture,
    Site::IdentityProbeAdmitted,
    Site::IdentityEmptyProbe,
    Site::CertifiedBaseAdmitted,
    Site::CertifiedPopAdmitted,
    Site::CertifiedRhsAdmitted,
    Site::CertifiedViewAdmitted,
    Site::CertifiedHeadAdmitted,
    Site::CertifiedFirstAdmitted,
    Site::BoundaryChecksAdmitted,
    Site::BoundaryLeftEmptyAdmitted,
    Site::BoundaryRightEmptyAdmitted,
    Site::BoundaryLinksAdmitted,
    Site::BoundaryViewAdmitted,
    Site::BoundaryBodyAdmitted,
    Site::NumericCaptureAdmitted,
    Site::NumericTurnAdmitted,
    Site::NumericPublishAdmitted,
    Site::BoundaryCompleted,
    Site::TailMaskAdmitted,
    Site::TailMarkAdmitted,
    Site::TailTurnAdmitted,
    Site::TailWork,
    Site::BorrowedRightStep,
    Site::BorrowedRightTail,
    Site::EmptySelectorAdmitted,
    Site::EmptySelectorSkipped,
    Site::FinalFlatAdmitted,
    Site::FinalSharedAdmitted,
    Site::FinalStepAdmitted,
    Site::FinalTailAdmitted,
    Site::ScalarCaptureAdmitted,
    Site::ScalarTurnAdmitted,
    Site::ScalarPublishAdmitted,
];

fn observe(fixture: &str, revision: &str) -> bool {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(fixture);
    let digest = fixture_digest(&root);
    let mut binding = Binding::caller_labelled(fixture, digest);
    binding.caller_revision = Some(std::array::from_fn(|i| {
        u8::from_str_radix(&revision[i * 2..i * 2 + 2], 16).unwrap()
    }));

    let capture = Capture::begin(binding).unwrap();
    let outcome = with_authenticated_project_reporting(
        &root.join("semaprax.toml"),
        |snapshot| snapshot.check(),
        |report| report,
    );
    let report = capture.finish().unwrap();
    let c = report.counts;
    let digest = crate::report_digest::sha256::hex_text("", digest);
    let status = if outcome.is_ok() {
        "checked"
    } else {
        "refused"
    };
    eprintln!(
        "OPT3268 fixture={fixture} revision={revision} sha256={digest} builder_bytes=67108864 \
         status={status} build={:?} started={} ended={} succeeded={} unwound={} \
         counts_complete={} detail_complete={} overflow={} events/admitted_bytes",
        report.build,
        c.started,
        c.ended,
        c.succeeded,
        c.unwound,
        report.counts_complete,
        report.detail_complete,
        report.overflow
    );
    for &site in SITES {
        eprintln!(
            "OPT3268 fixture={fixture} {site:?}={}/{}",
            c.at(site),
            c.admitted_bytes[site as usize]
        );
    }

    assert_eq!(report.binding, binding);
    assert_eq!(report.build, Build::InstrumentedProductionAlgorithm);
    assert_eq!(fixture_digest(&root), binding.source_sha256);
    assert!(report.counts_complete && !report.overflow);
    assert_eq!(c.started, c.ended);
    assert_eq!(c.unwound, 0);
    for (index, &site) in SITES.iter().enumerate() {
        assert_eq!(site as usize, index);
    }
    assert_eq!(SITES.len(), c.events.len());
    assert!(c.at(Site::IdentityHit) <= c.at(Site::CertifiedFirstAdmitted));
    assert!(c.at(Site::CertifiedFirstAdmitted) <= c.at(Site::CertifiedRhsAdmitted));
    if let Err(failure) = outcome {
        let errors = failure.into_legacy_unfunded();
        eprintln!("OPT3268 fixture={fixture} {errors:?}");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, "SPX-G171");
        assert_eq!(
            errors[0].message,
            "Workspace Semantic Graph `builder_bytes` exceeds 67108864"
        );
        return false;
    }
    c.succeeded > 0 && c.at(Site::PairPrepared) > 0 && c.at(Site::IdentityHit) > 0
}

#[test]
#[ignore = "requires the disposable 64 MiB image and its verified GITHUB_SHA"]
fn authenticated_checks_at_64_mib() {
    // The production Project loader uses this private constant. Its Project
    // graph omits the limits exposed by the separate Workspace graph.
    let graph = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/workspace_graph.rs");
    let source = rust_sources::module_source(&graph);
    assert!(source.starts_with(include_str!("../../src/workspace_graph.rs")));
    assert_eq!(
        source
            .lines()
            .filter(|line| *line == "pub(crate) const MAX_BUILDER_BYTES: usize = 64 * 1024 * 1024;")
            .count(),
        1
    );
    let revision = std::env::var("GITHUB_SHA").unwrap();
    assert_eq!(revision.len(), 40);
    assert!(revision.bytes().all(|b| b.is_ascii_hexdigit()));
    let mut reached = false;
    for fixture in [
        "catalog-scoped-record-successor",
        "shiftsim-typed-record-successor",
        "catalog-normalizer-project",
    ] {
        reached |= observe(fixture, &revision);
    }
    assert!(reached, "no checked application completed a certified head");
}

#[path = "plan_census/completed.rs"]
mod completed;
