//! Build each real application's existing generator route; never edit its logic.
use crate::hir::ResolvedProgram;
use crate::project::{self, JsonCodecPlanEntry, JsonCodecProfile};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Instant;

use crate::test_temp_dir::TempDir;

const LABEL: &str = "replay-measure";
const APPLICATIONS: [(&str, Option<&str>); 3] = [
    ("catalog-scoped-record-successor", Some("catalog")),
    ("shiftsim-typed-record-successor", Some("shiftsim")),
    ("catalog-normalizer-project", None),
];

fn copy_directory(source: &Path, target: &Path) {
    std::fs::create_dir_all(target).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy_directory(&entry.path(), &target.join(entry.file_name()));
        } else {
            std::fs::copy(entry.path(), target.join(entry.file_name())).unwrap();
        }
    }
}
fn copy_application(source: &Path, target: &Path) {
    copy_directory(&source.join("src"), &target.join("src"));
    std::fs::copy(source.join("semaprax.toml"), target.join("semaprax.toml")).unwrap();
}

fn digest(root: &Path) -> String {
    let mut paths = vec![root.join("semaprax.toml")];
    paths.extend(
        std::fs::read_dir(root.join("src"))
            .unwrap()
            .map(|e| e.unwrap().path()),
    );
    paths.sort_unstable();
    let mut hash = Sha256::new();
    for path in paths {
        assert!(
            path.is_file(),
            "application source directory must stay flat"
        );
        let name = path
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .unwrap()
            .as_bytes();
        let bytes = std::fs::read(&path).unwrap();
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name);
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
    format!("{:x}", crate::digest_hex::LowerHex(hash.finalize()))
}
fn generate(root: &Path, prefix: &str) -> Result<(), Vec<crate::diagnostic::Diagnostic>> {
    let entries = [
        JsonCodecPlanEntry {
            source_path: "src/request.spx".to_owned(),
            record_id: format!("{prefix}.request"),
            profile: if prefix == "catalog" {
                JsonCodecProfile::StreamUtf8OwnedRequest {
                    max_string_bytes: 16,
                }
            } else {
                JsonCodecProfile::StreamOwnedRequest
            },
        },
        JsonCodecPlanEntry {
            source_path: "src/response.spx".to_owned(),
            record_id: format!("{prefix}.report"),
            profile: JsonCodecProfile::CollectionResponse {
                max_string_bytes: 16,
            },
        },
    ];
    let bundle = project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        let revision = snapshot.retain_revision();
        let bundle = project::derive_json_codec_plan(&revision, &entries)?;
        project::verify_json_codec_plan(&revision, &entries, &bundle)?;
        Ok(bundle)
    })?;
    for entry in &bundle.entries {
        let candidate = bundle
            .candidate_sources
            .iter()
            .find(|s| s.path == entry.source_path)
            .unwrap();
        std::fs::write(root.join(&candidate.path), &candidate.source).unwrap();
    }
    // The actual command body used by each owning corpus, without a source
    // workaround, weaker profile, or altered constants.
    std::fs::copy(root.join("src/app.command.spx"), root.join("src/app.spx")).unwrap();
    Ok(())
}
pub(super) fn run(report: impl Fn(&str, &str, &ResolvedProgram)) {
    assert_eq!(crate::workspace_graph::MAX_BUILDER_BYTES, 134_217_728);
    assert_eq!(
        project::ProjectExecutionOptions::default().max_steps,
        1_000_000
    );
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (name, prefix) in APPLICATIONS {
        let original = repository.join("examples").join(name);
        let original_digest = digest(&original);
        let scratch = TempDir::new(LABEL);
        copy_application(&original, &scratch);
        let (result, preparation_wall_ns) =
            crate::workspace_graph::forecast_observation::observe(name, || {
                let preparation = Instant::now();
                let generated = prefix.map_or(Ok(()), |p| generate(&scratch, p));
                let result = generated.and_then(|()| {
                    project::with_authenticated_project(
                        &scratch.join("semaprax.toml"),
                        |snapshot| {
                            // Full ordinary project authentication precedes measurement.
                            crate::hir::validate(snapshot.public_api_program())
                                .map_err(|e| vec![e])?;
                            Ok(snapshot.retain_revision())
                        },
                    )
                });
                (
                    result,
                    u64::try_from(preparation.elapsed().as_nanos()).unwrap(),
                )
            });
        let effective_digest = digest(&scratch);
        eprintln!(
            "{}",
            serde_json::json!({
                "schema":"semaprax.replay-constructor-preparation.v1","application":name,
                "original_source_sha256":original_digest,"effective_source_sha256":effective_digest,
                "preparation_wall_ns":preparation_wall_ns,
                "preparation_scope":"unchanged generator derive/replay, full project and HIR validation; file copy and component serialization excluded",
                "admission":match &result {Ok(_)=>"accepted",Err(_)=>"refused"},
                "diagnostics":result.as_ref().err().map(|errors| errors.iter().map(|e|
                    format!("{}: {}",e.code,e.message)).collect::<Vec<_>>()),
                "application_execution":"not performed",
                "builder_limit":crate::workspace_graph::MAX_BUILDER_BYTES,
                "ordinary_execution_fuel":project::ProjectExecutionOptions::default().max_steps,
                "receiving_route":"fresh scratch with_authenticated_project; no retained frontend supplied",
                "forecast_interpretation":"completed module components are not global execution peaks; incomplete final passes report null totals",
                "fixed_context":"source/snapshot and observer initialization excluded from paired constructor samples"
            })
        );
        assert_eq!(
            digest(&original),
            original_digest,
            "measurement must not rewrite original application"
        );
        if let Ok(revision) = result {
            report(name, &effective_digest, revision.public_api_program());
        }
    }
}

#[test]
fn occupied_application_scratch_cannot_change_the_measured_source_inventory() {
    let parent = TempDir::new("replay-measure-parent");
    let stale = TempDir::new_in(&parent, LABEL);
    std::fs::create_dir(stale.join("src")).unwrap();
    let marker = stale.join("src/stale.spx");
    std::fs::write(&marker, b"unlisted source from another test invocation").unwrap();

    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    for (name, _) in APPLICATIONS {
        let original = examples.join(name);
        let fresh = TempDir::new_in(&parent, LABEL);
        copy_application(&original, &fresh);
        assert_eq!(digest(&fresh), digest(&original), "{name}");
    }
    assert_eq!(
        std::fs::read(marker).unwrap(),
        b"unlisted source from another test invocation"
    );
}

/// Capture only the current refusing pass. The independent Project/CLI owners
/// must report the same diagnostic before any row can be used (#3299).
#[test]
#[ignore = "diagnostic only, requires the original 64 MiB image and matched owner logs"]
fn original_cap_forecast_rows() {
    observe_cap_owners(false);
}

/// Same receiving routes as #3299. Require the exact independent owner
/// transcript even after the final retained-validation pre-charge fits.
#[test]
#[ignore = "diagnostic only, requires original 64 MiB and matched owner logs"]
fn original_cap_owner_outcomes() {
    observe_cap_owners(true);
}

// The CLI check at source_execution/diagnostic_pages.rs pays for its
// actual result tuple and the hint mapper borrowing manifest and detail.
// The legacy loader, a unit result or a captureless mapper changes the
// live ledger. This fixture has an explicit manifest and neither lock.
fn check_normalizer(
    manifest: &Path,
    detail: bool,
) -> Result<(), Vec<crate::diagnostic::Diagnostic>> {
    use crate::diagnostic::Diagnostic;
    project::with_authenticated_project_reporting(
        manifest,
        |snapshot| {
            snapshot.check()?;
            Ok((
                snapshot.manifest().name().to_owned(),
                snapshot.project_revision().to_owned(),
                Vec::<Diagnostic>::new(),
            ))
        },
        |errors| {
            assert!(Path::is_file(manifest));
            if detail {
                project::type_detail::explain_saved(manifest, errors)
            } else {
                errors
            }
        },
    )
    .map(|_| ())
    .map_err(|failure| {
        // A report may borrow its first reservation site separately from
        // the diagnostic. Capture the caller's exact output in both forms.
        let mut human = String::new();
        let mut json = String::new();
        failure.write_lines(&mut human, false).unwrap();
        failure.write_lines(&mut json, true).unwrap();
        let row: serde_json::Value = serde_json::from_str(&json).unwrap();
        let mut errors = failure.into_legacy_unfunded();
        assert_eq!(errors.len(), 1);
        let diagnostic = &mut errors[0];
        let help = row["help"].as_str().unwrap();
        let suffix = help
            .strip_prefix(diagnostic.help.as_deref().unwrap())
            .unwrap();
        assert!(suffix.is_empty() || suffix.starts_with(" Reservation caller: "));
        diagnostic.help = Some(help.to_owned());
        assert_eq!(json, format!("{}\n", diagnostic.json()));
        assert_eq!(human, format!("{diagnostic}\n"));
        errors
    })
}

fn observe_cap_owners(allow_complete: bool) {
    assert_eq!(crate::workspace_graph::MAX_BUILDER_BYTES, 67_108_864);
    for (name, prefix) in APPLICATIONS.into_iter().skip(1) {
        let report = crate::workspace_graph::forecast_observation::Report::prepare(name);
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join(name);
        let original = digest(&source);
        let scratch = TempDir::new(LABEL);
        copy_application(&source, &scratch);
        assert_eq!(digest(&scratch), original);
        if allow_complete && prefix.is_none() {
            for lock in [project::PROJECT_LOCK_FILE, project::CONTRACT_LOCK_FILE] {
                for root in [source.as_path(), &*scratch] {
                    assert_eq!(
                        std::fs::symlink_metadata(root.join(lock))
                            .unwrap_err()
                            .kind(),
                        std::io::ErrorKind::NotFound
                    );
                }
            }
        }
        let result = {
            let _capture = report.capture();
            match prefix {
                Some(prefix) => generate(&scratch, prefix),
                None if allow_complete => check_normalizer(&scratch.join("semaprax.toml"), false),
                None => {
                    project::with_authenticated_project(&scratch.join("semaprax.toml"), |_| Ok(()))
                }
            }
        };
        assert_eq!(digest(&source), original);
        let errors = match result {
            Err(errors) => {
                assert_eq!(errors.len(), 1);
                assert_eq!(errors[0].code, "SPX-G171");
                errors
            }
            Ok(()) if allow_complete => Vec::new(),
            Ok(()) => panic!("re-evaluate the diagnostic probe after admission"),
        };
        // A successful generation installs both codecs in this private
        // directory. An error, or a read-only project, must leave it intact.
        if !errors.is_empty() || prefix.is_none() {
            assert_eq!(digest(&scratch), original);
        }
        let error = errors.first();
        // Derive the target's per-entry and nonempty fixed allowance
        // independently of the observed live directory.
        let directory = crate::hir::retained_scalar_directory_bound;
        let one = directory(1).unwrap();
        let stride = directory(2).unwrap().checked_sub(one).unwrap();
        assert_eq!(directory(0), Some(0));
        assert!(stride > 0 && one > stride);
        eprintln!(
            "{}",
            serde_json::json!({
                "schema": "semaprax.forecast-owner.v1", "application": name, "source": original,
                "message": error.map(|e| &e.message), "help": error.map(|e| &e.help),
                "code": error.map(|e| e.code), "directory_fixed": one - stride,
                "directory_entry": stride,
            })
        );
    }
}

/// Original codec generation only. Compare the settled terminal attempt with
/// the separate Project owner using scripts/opt3372_catalog.py. The largest
/// debit can belong to a discarded retry and cannot identify the refusal.
#[test]
#[ignore = "diagnostic only, requires the original 64 MiB image and matched Catalog23 log"]
fn original_cap_catalog_trace() {
    use crate::bounded_output::stage_debits::{take_completed, take_last_completed};
    const CAP: usize = 67_108_864;
    assert_eq!(crate::workspace_graph::MAX_BUILDER_BYTES, CAP);
    let (name, prefix) = APPLICATIONS[0];
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(name);
    let original = digest(&source);
    let scratch = TempDir::new(LABEL);
    copy_application(&source, &scratch);
    assert_eq!(digest(&scratch), original);

    // Mirror catalog_scoped_records::stage, including its canonical fixed point.
    let canonical =
        |text: &str| crate::format::canonical(&crate::parse(text, "application-json.spx").unwrap());
    assert_eq!(std::fs::read_dir(scratch.join("src")).unwrap().count(), 9);
    for file in [
        "app",
        "app.command",
        "request",
        "response",
        "model",
        "order",
        "restock",
        "publication",
        "tests",
    ] {
        let path = scratch.join(format!("src/{file}.spx"));
        let text = canonical(&std::fs::read_to_string(&path).unwrap());
        assert_eq!(canonical(&text), text);
        std::fs::write(path, text).unwrap();
    }
    let staged = digest(&scratch);
    take_completed();
    take_last_completed();
    let result = generate(&scratch, prefix.unwrap());
    let last = take_last_completed().expect("Catalog must reach a resolved-core attempt");
    let maximum = take_completed().unwrap();
    assert_eq!(digest(&source), original);
    assert_eq!(last.initial, CAP);
    assert!(last.consumed <= maximum.consumed && maximum.consumed <= CAP);
    assert_eq!(last.sum(), last.consumed);
    assert_eq!(last.operation_debits.sum(), last.consumed);
    let (help, refusal) = match result {
        Ok(()) => {
            assert!(last.first_operation_refusal.is_none() && last.first_site.is_none());
            (None, None)
        }
        Err(errors) => {
            assert_eq!(digest(&scratch), staged);
            assert_eq!(errors.len(), 1);
            let error = &errors[0];
            assert_eq!(error.code, "SPX-G171");
            assert_eq!(
                error.message,
                "Workspace Semantic Graph `builder_bytes` exceeds 67108864"
            );
            let first = last
                .first_operation_refusal
                .expect("terminal ledger refusal");
            let site = last.first_site.expect("recorded static caller");
            let stage = first.stage.expect("scoped refusal").label();
            let help = error.help.clone().unwrap();
            assert!(help.contains(&format!(
                "resolved-core phase first sticky ledger refusal: requested {} bytes with {} remaining and {} reserved floor. Authenticated internal stage: {stage}.",
                first.requested, first.remaining, first.floor
            )));
            let row = serde_json::json!({
                "stage":stage, "requested":first.requested, "remaining":first.remaining,
                "floor":first.floor, "file":site.file(), "line":site.line(), "column":site.column()
            });
            (Some(help), Some(row))
        }
    };
    // Bind this test binary to the observed sources even when Cargo reuses
    // prior build artifacts. Hash only after the actual budget has settled.
    let compiled =
        |bytes: &[u8]| format!("{:x}", crate::digest_hex::LowerHex(Sha256::digest(bytes)));
    let files = serde_json::json!({
        "src/bounded_output.rs": compiled(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/bounded_output.rs"))),
        "src/workspace_graph.rs": compiled(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/workspace_graph.rs"))),
        "src/workspace_graph/validation.rs": compiled(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/workspace_graph/validation.rs")))
    });
    eprintln!(
        "OPT3372 {}",
        serde_json::json!({
            "source":original, "canonical":staged, "mode":last.mode, "compiled":files,
            "initial":last.initial, "prebound":last.prebound, "layouts":last.layouts,
            "maximum_consumed":maximum.consumed, "consumed":last.consumed,
            "help":help, "first":refusal
        })
    );
}
