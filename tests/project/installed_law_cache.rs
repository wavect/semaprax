//! Installed solver reuse and persisted proof replay on exact Project revisions.
use crate::law_fixture::{fresh_project, laws, provisioned, requirement};
#[cfg(unix)]
use semaprax::proof_export::installed_project::prove_postcondition_lean_cached;
use semaprax::{
    assurance_manifest::{
        law_set::strict::{self, StrictLawPolicy},
        modular_law::cache::ProofTaskCache,
    },
    proof_export::{installed::ToolKind, installed_project::prove_postcondition_z3_cached},
};
use std::collections::BTreeMap;

#[test]
#[ignore = "requires explicitly provisioned installed Z3"]
fn installed_project_postcondition_cache_reuses_proof_query_with_fresh_domain_witness() {
    let project = fresh_project("direct-cache", false);
    let revision = project.revision();
    let tool = provisioned(&project, ToolKind::Z3);
    let mut cache = ProofTaskCache::for_project(project.path()).unwrap();
    let original = std::fs::read_to_string(project.path().join("src/app.spx")).unwrap();
    let (cold, cold_work) = prove_postcondition_z3_cached(
        project.path(),
        &revision,
        "src/app.spx",
        "fresh.seventeen",
        0,
        &tool,
        &mut cache,
    )
    .expect("installed Z3 domain symbols must be replayed as authored source names");
    assert_eq!((cold_work.fresh, cold_work.reused), (1, 0));
    let (warm, warm_work) = prove_postcondition_z3_cached(
        project.path(),
        &revision,
        "src/app.spx",
        "fresh.seventeen",
        0,
        &tool,
        &mut cache,
    )
    .unwrap();
    assert_eq!((warm_work.fresh, warm_work.reused), (0, 1));
    let laws = laws(&revision, ToolKind::Z3);
    let policy = StrictLawPolicy::new(
        laws.clone(),
        BTreeMap::from([("fresh.law.seventeen".into(), requirement(&tool))]),
    )
    .unwrap();
    let cold_report = strict::derive(&revision, &laws, &policy, &[cold]).unwrap();
    let warm_report =
        strict::derive(&revision, &laws, &policy, std::slice::from_ref(&warm)).unwrap();
    assert_eq!(cold_report, warm_report);
    strict::require(
        &warm_report,
        &revision,
        &laws,
        &policy,
        std::slice::from_ref(&warm),
    )
    .unwrap();

    let changed = original.replace("result == a + 17", "result == a + 18");
    assert_ne!(changed, original);
    std::fs::write(project.path().join("src/app.spx"), changed).unwrap();
    let false_revision = project.revision();
    assert!(prove_postcondition_z3_cached(
        project.path(),
        &false_revision,
        "src/app.spx",
        "fresh.seventeen",
        0,
        &tool,
        &mut cache,
    )
    .is_err());
    assert!(strict::derive(&false_revision, &laws, &policy, &[warm]).is_err());
    std::fs::write(project.path().join("src/app.spx"), original).unwrap();
    let restored = project.revision();
    let (_, restored_work) = prove_postcondition_z3_cached(
        project.path(),
        &restored,
        "src/app.spx",
        "fresh.seventeen",
        0,
        &tool,
        &mut cache,
    )
    .unwrap();
    assert_eq!((restored_work.fresh, restored_work.reused), (0, 1));
}

#[test]
#[cfg(unix)]
#[ignore = "requires explicitly provisioned installed Lean and private Unix cache root"]
fn installed_project_lean_cache_reuses_checked_axiom_report_with_current_certificate() {
    use semaprax::semantic_cache_store::{initialize, load_modular_proofs, persist_modular_proofs};
    use std::os::unix::fs::PermissionsExt;

    let project = fresh_project("direct-lean-cache", false);
    let revision = project.revision();
    let tool = provisioned(&project, ToolKind::Lean);
    let mut cache = ProofTaskCache::for_project(project.path()).unwrap();
    let original = std::fs::read_to_string(project.path().join("src/app.spx")).unwrap();
    let prove = |revision: &semaprax::project::ProjectRevision, cache: &mut ProofTaskCache| {
        prove_postcondition_lean_cached(
            project.path(),
            revision,
            "src/app.spx",
            "fresh.seventeen",
            0,
            &tool,
            cache,
        )
    };
    let (cold, cold_work) = prove(&revision, &mut cache).unwrap();
    assert_eq!((cold_work.fresh, cold_work.reused), (1, 0));

    let private = project.path().join("proof-cache");
    std::fs::create_dir(&private).unwrap();
    std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o700)).unwrap();
    initialize(&private).unwrap();
    let receipt = persist_modular_proofs(&private, &cache).unwrap();
    let mut restored = load_modular_proofs(&private, receipt.entry_digest()).unwrap();
    let (warm, warm_work) = prove(&revision, &mut restored).unwrap();
    assert_eq!((warm_work.fresh, warm_work.reused), (0, 1));
    let laws = laws(&revision, ToolKind::Lean);
    let policy = StrictLawPolicy::new(
        laws.clone(),
        BTreeMap::from([("fresh.law.seventeen".into(), requirement(&tool))]),
    )
    .unwrap();
    let cold_report = strict::derive(&revision, &laws, &policy, &[cold]).unwrap();
    let warm_report =
        strict::derive(&revision, &laws, &policy, std::slice::from_ref(&warm)).unwrap();
    assert_eq!(cold_report, warm_report);
    strict::require(
        &warm_report,
        &revision,
        &laws,
        &policy,
        std::slice::from_ref(&warm),
    )
    .unwrap();

    let changed = original.replace("result == a + 17", "result == a + 18");
    assert_ne!(changed, original);
    std::fs::write(project.path().join("src/app.spx"), changed).unwrap();
    let false_revision = project.revision();
    assert!(prove(&false_revision, &mut restored).is_err());
    assert!(strict::derive(&false_revision, &laws, &policy, &[warm]).is_err());
    std::fs::write(project.path().join("src/app.spx"), original).unwrap();
    let restored_revision = project.revision();
    let (_, reused) = prove(&restored_revision, &mut restored).unwrap();
    assert_eq!((reused.fresh, reused.reused), (0, 1));
}
