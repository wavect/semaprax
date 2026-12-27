//! Completed public codec and Normalizer checks. This is separate from the
//! original-cap gate and never substitutes the bootstrap for the candidate.
use super::{fixture_digest, Binding, Build, Capture, Path, Site, SITES};
use semaprax::project::{self, JsonCodecPlanEntry, JsonCodecProfile};
use semaprax::workflow_profile::plan_comparison::{CoreDebitAlgorithm, CoreDebitOutcome};

fn completed<T>(fixture: &str, operation: impl FnOnce(&Path) -> T) -> T {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(fixture);
    let mut binding = Binding::caller_labelled(fixture, fixture_digest(&root));
    let revision = std::env::var("GITHUB_SHA").unwrap();
    assert_eq!(revision.len(), 40);
    assert!(revision.bytes().all(|b| b.is_ascii_hexdigit()));
    binding.caller_revision = Some(std::array::from_fn(|i| {
        u8::from_str_radix(&revision[i * 2..i * 2 + 2], 16).unwrap()
    }));
    let capture = Capture::begin(binding).unwrap();
    let value = operation(&root.join("semaprax.toml"));
    let report = capture.finish().unwrap();
    assert_eq!(report.binding, binding);
    assert_eq!(fixture_digest(&root), binding.source_sha256);
    assert_eq!(report.build, Build::InstrumentedProductionAlgorithm);
    let c = report.counts;
    assert!(report.counts_complete && !report.overflow);
    assert_eq!(c.started, c.ended);
    assert_eq!(c.unwound, 0);
    assert!(c.succeeded > 0 && c.at(Site::PairPrepared) > 0);
    assert!(c.at(Site::IdentityHit) <= c.at(Site::CertifiedFirstAdmitted));
    assert!(c.at(Site::CertifiedFirstAdmitted) <= c.at(Site::CertifiedRhsAdmitted));
    let core = &report.resolved_core;
    assert_eq!(
        core.algorithm,
        CoreDebitAlgorithm::InstrumentedProductionAlgorithm
    );
    assert!(core.complete && !core.overflow && !core.lost && !core.invalid);
    assert!(core.entered_attempts > 0);
    assert_eq!(core.stored_attempts, core.entered_attempts);
    assert_eq!(core.final_attempt_ordinal, Some(core.entered_attempts - 1));
    let digest = crate::report_digest::sha256::hex_text("", binding.source_sha256);
    eprintln!("PLAN fixture={fixture} revision={revision} source={digest} owners={}/{} detail_complete={}",c.succeeded,c.started,report.detail_complete);
    for (ordinal, a) in core.attempts[..core.stored_attempts].iter().enumerate() {
        assert_eq!(a.ordinal, ordinal);
        assert!(a.complete && !a.invalid && !a.unwound);
        assert_eq!(a.initial, 128 * 1024 * 1024);
        assert_eq!(a.stage_sum(), Some(a.consumed));
        assert_eq!(a.operation_sum(), Some(a.consumed));
        assert_eq!(a.remaining.checked_add(a.consumed), Some(a.initial));
        eprintln!(
            "attempt={ordinal} mode={} prebound={} layouts={} consumed={} outcome={:?}",
            a.mode, a.prebound, a.layouts, a.consumed, a.outcome
        );
        for (stage, amount) in core.stage_labels.iter().zip(a.stage_debits) {
            if amount != 0 {
                eprintln!("  {stage}={amount}");
            }
        }
    }
    let last = &core.attempts[core.entered_attempts - 1];
    assert_eq!(last.outcome, CoreDebitOutcome::Succeeded);
    assert!(!last.refused && last.first_refusal.is_none());
    assert_eq!(SITES.len(), c.events.len());
    for (i, &site) in SITES.iter().enumerate() {
        assert_eq!(site as usize, i);
        eprintln!("{site:?}={}/{}", c.at(site), c.admitted_bytes[i]);
    }
    value
}

#[test]
#[ignore = "requires a clean 128 MiB profiling build with its verified GITHUB_SHA"]
fn completed_application_debits_and_plan_events() {
    for (fixture, name, request) in [
        (
            "catalog-scoped-record-successor",
            "catalog",
            JsonCodecProfile::StreamUtf8OwnedRequest {
                max_string_bytes: 16,
            },
        ),
        (
            "shiftsim-typed-record-successor",
            "shiftsim",
            JsonCodecProfile::StreamOwnedRequest,
        ),
    ] {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join(fixture);
        let revision = project::with_authenticated_project(&root.join("semaprax.toml"), |s| {
            Ok(s.retain_revision())
        })
        .unwrap();
        let entries = [
            JsonCodecPlanEntry {
                source_path: "src/request.spx".into(),
                record_id: format!("{name}.request"),
                profile: request,
            },
            JsonCodecPlanEntry {
                source_path: "src/response.spx".into(),
                record_id: format!("{name}.report"),
                profile: JsonCodecProfile::CollectionResponse {
                    max_string_bytes: 16,
                },
            },
        ];
        // Only derivation is captured. Independent verification regenerates
        // the complete checked bundle outside the observed interval.
        let bundle = completed(fixture, |_| {
            project::derive_json_codec_plan(&revision, &entries).unwrap()
        });
        project::verify_json_codec_plan(&revision, &entries, &bundle).unwrap();
        assert_ne!(
            bundle.candidate_project_revision,
            bundle.authored_project_revision
        );
        assert_eq!(bundle.entries.len(), entries.len());
        eprintln!(
            "authored={} candidate={}",
            bundle.authored_project_revision, bundle.candidate_project_revision
        );
    }
    let id = completed("catalog-normalizer-project", |path| {
        project::with_authenticated_project_reporting(
            path,
            |s| {
                s.check()?;
                Ok(s.project_revision().to_owned())
            },
            |r| r,
        )
        .map_err(|e| e.into_legacy_unfunded())
        .unwrap()
    });
    eprintln!("checked={id}");
}
