//! LAW-04's first strict Project/candidate evidence join; no external solver runs.
use super::*;
use semaprax::assurance_manifest::law_set::workflow;
use semaprax::assurance_manifest::{
    law_set::strict::{self, RequiredLawEvidence, StrictLawPolicy},
    model_checking as mc,
};
use semaprax::project::{ProjectCandidate, ProjectRevision};
use std::{collections::BTreeMap, sync::Arc};

fn revision(fixture: &Fixture) -> Arc<ProjectRevision> {
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        Ok(snapshot.retain_revision())
    })
    .unwrap()
}
fn architecture_module() -> LawModule {
    let mut declared = module();
    declared.laws[0] = LawDefinition {
        law_id: "calculator.architecture".into(),
        selector: LawSelector::ForbidReaches {
            claim_id: "no-divide".into(),
            from: "calculator.is-negative".into(),
            to: "calculator.divide".into(),
        },
        assumption_ids: vec![],
        requires_laws: vec![],
        evidence: EvidenceRequirement::CompilerProved,
    };
    declared
}
fn policy(laws: &LawSet, id: &str, requirement: RequiredLawEvidence) -> StrictLawPolicy {
    StrictLawPolicy::new(laws.clone(), BTreeMap::from([(id.into(), requirement)])).unwrap()
}
fn lean_requirement() -> RequiredLawEvidence {
    RequiredLawEvidence::PinnedLeanSource {
        toolchain: semaprax::proof_export::PINNED_TOOLCHAIN.into(),
        accepted_assumptions: semaprax::proof_export::ASSUMPTIONS
            .iter()
            .map(|(id, _)| (*id).into())
            .collect(),
        accepted_axioms: semaprax::proof_export::kernel_report::STANDARD_AXIOMS
            .iter()
            .map(|id| (*id).into())
            .collect(),
    }
}

#[test]
fn strict_law_compiler_success_replays_exact_candidate_policy_and_report() {
    let fixture = Fixture::new("strict-law-compiler");
    let revision = revision(&fixture);
    let laws = LawSet::derive(&revision, "checked-v1", vec![architecture_module()]).unwrap();
    let policy = policy(
        &laws,
        "calculator.architecture",
        RequiredLawEvidence::CompilerStatic,
    );
    let report = strict::derive(&revision, &laws, &policy, &[]).unwrap();
    strict::require(&report, &revision, &laws, &policy, &[]).unwrap();
    let candidate = ProjectCandidate::open(revision.clone(), revision.project_revision()).unwrap();
    let report = candidate
        .strict_law_assurance(candidate.candidate_digest(), &laws, &policy, &[])
        .unwrap();
    candidate
        .require_strict_law_assurance(&report, &laws, &policy, &[])
        .unwrap();
    assert_code(
        candidate.require_strict_law_assurance(
            &report.replace(
                "\"publication_authority\":false",
                "\"publication_authority\":true",
            ),
            &laws,
            &policy,
            &[],
        ),
        "SPX-LW104",
    );
    assert!(report.contains("\"publication_authority\":false"));
}

#[test]
fn candidate_strict_workflow_binds_failure_detail_to_exact_candidate() {
    let fixture = Fixture::new("strict-candidate-workflow");
    let base = revision(&fixture);
    let laws = LawSet::derive(&base, "checked-v1", vec![module()]).unwrap();
    let policy = policy(
        &laws,
        "calculator.divide.nonzero",
        RequiredLawEvidence::CompilerStatic,
    );
    let candidate = ProjectCandidate::open(base.clone(), base.project_revision()).unwrap();
    let digest = candidate.candidate_digest();
    let summary = wire(
        &candidate
            .strict_law_workflow_summary(digest, &laws, &policy, &[], &[], 0, 1, 8192)
            .unwrap(),
    );
    assert_eq!(summary["candidate_digest"], digest);
    assert_eq!(summary["view"]["accepted"], false);
    assert_eq!(summary["view"]["counts"]["required"], 1);
    let detail = wire(
        &candidate
            .strict_law_workflow_detail(
                digest,
                &laws,
                &policy,
                &[],
                &[],
                "calculator.divide.nonzero",
                8192,
            )
            .unwrap(),
    );
    assert_eq!(detail["candidate_digest"], digest);
    assert_eq!(detail["view"]["law"]["satisfied"], false);
    assert!(candidate
        .strict_law_workflow_summary(
            "sha256:0000000000000000000000000000000000000000000000000000000000000000",
            &laws,
            &policy,
            &[],
            &[],
            0,
            1,
            8192,
        )
        .is_err());
}

#[test]
fn strict_law_missing_inventory_clause_or_requirement_cannot_pass_empty() {
    let fixture = Fixture::new("strict-law-omissions");
    let base = revision(&fixture);
    let laws = LawSet::derive(&base, "checked-v1", vec![module()]).unwrap();
    assert_code(
        StrictLawPolicy::new(laws.clone(), BTreeMap::new()),
        "SPX-LW101",
    );
    let policy = policy(
        &laws,
        "calculator.divide.nonzero",
        RequiredLawEvidence::CompilerStatic,
    );
    let empty = LawSet::derive(&base, "checked-v1", vec![]).unwrap();
    let missing = strict::derive(&base, &empty, &policy, &[]).unwrap();
    assert_eq!(wire(&missing)["counts"]["required"], 1);
    assert_code(
        strict::require(&missing, &base, &empty, &policy, &[]),
        "SPX-LW130",
    );
    patch_core(&fixture, "    requires right != 0\n", "");
    let changed = revision(&fixture);
    let laws = LawSet::derive(&changed, "checked-v1", vec![module()]).unwrap();
    let missing = strict::derive(&changed, &laws, &policy, &[]).unwrap();
    assert_code(
        strict::require(&missing, &changed, &laws, &policy, &[]),
        "SPX-LW130",
    );
    assert_eq!(wire(&missing)["counts"]["required"], 1);
}

#[test]
fn strict_workflow_keeps_failed_verdict_and_replays_exact_proof_inventory() {
    let fixture = Fixture::new("strict-law-workflow");
    let current = revision(&fixture);
    let laws = LawSet::derive(&current, "checked-v1", vec![module()]).unwrap();
    let policy = policy(
        &laws,
        "calculator.divide.nonzero",
        RequiredLawEvidence::CompilerStatic,
    );
    let report = strict::derive(&current, &laws, &policy, &[]).unwrap();
    let first = wire(
        &workflow::strict_summary(&report, &current, &laws, &policy, &[], &[], 0, 1, 8192).unwrap(),
    );
    assert_eq!(first["accepted"], false);
    assert_eq!(first["counts"]["required"], 1);
    assert_eq!(first["counts"]["satisfied"], 0);
    assert_eq!(first["laws"][0]["law_id"], "calculator.divide.nonzero");
    assert_eq!(first["laws"][0]["satisfied"], false);
    let empty_page = wire(
        &workflow::strict_summary(&report, &current, &laws, &policy, &[], &[], 1, 1, 8192).unwrap(),
    );
    assert_eq!(empty_page["accepted"], false);
    assert_eq!(empty_page["counts"], first["counts"]);
    let detail = wire(
        &workflow::strict_detail(
            &report,
            &current,
            &laws,
            &policy,
            &[],
            &[],
            "calculator.divide.nonzero",
            8192,
        )
        .unwrap(),
    );
    assert_eq!(detail["law"]["satisfied"], false);
    assert_eq!(detail["repair_target"], "implementation_or_proof");
    assert_code(
        workflow::strict_detail(
            &report.replace("\"accepted\":false", "\"accepted\":true"),
            &current,
            &laws,
            &policy,
            &[],
            &[],
            "calculator.divide.nonzero",
            8192,
        ),
        "SPX-LW104",
    );
}

#[test]
fn strict_law_runtime_and_unavailable_proofs_never_satisfy_static_or_lowering() {
    let fixture = Fixture::new("strict-law-unavailable");
    let revision = revision(&fixture);
    let laws = LawSet::derive(&revision, "checked-v1", vec![module()]).unwrap();
    for requirement in [
        RequiredLawEvidence::CompilerStatic,
        lean_requirement(),
        RequiredLawEvidence::SmtSource,
        RequiredLawEvidence::VerifiedLowering,
    ] {
        let policy = policy(&laws, "calculator.divide.nonzero", requirement);
        let report = strict::derive(&revision, &laws, &policy, &[]).unwrap();
        assert_code(
            strict::require(&report, &revision, &laws, &policy, &[]),
            "SPX-LW130",
        );
        let mut forged = wire(&report);
        forged["accepted"] = serde_json::json!(true);
        let forged = format!("{}\n", serde_json::to_string(&forged).unwrap());
        assert_code(
            strict::require(&forged, &revision, &laws, &policy, &[]),
            "SPX-LW104",
        );
    }
}

#[test]
fn strict_law_reference_model_bounds_domain_and_universal_scope_are_distinct() {
    let fixture = Fixture::new("strict-law-model");
    let revision = revision(&fixture);
    let mut declared = module();
    declared.laws[0].selector = LawSelector::ModelProperty {
        model: ModelKind::Authorization,
        property: "no_uncertain_redispatch".into(),
    };
    declared.laws[0].evidence = EvidenceRequirement::ModelChecked;
    let laws = LawSet::derive(&revision, "checked-v1", vec![declared]).unwrap();
    let requirement = RequiredLawEvidence::ReferenceModel {
        model_digest: mc::model_digest(
            &mc::authorization_model::DESCRIPTOR,
            mc::authorization_model::BOUNDS,
        ),
        minimum_states: 64,
        minimum_depth: 10,
        minimum_transitions: 128,
    };
    let accepted = policy(&laws, "calculator.divide.nonzero", requirement.clone());
    let report = strict::derive(&revision, &laws, &accepted, &[]).unwrap();
    strict::require(&report, &revision, &laws, &accepted, &[]).unwrap();
    let mut deeper = requirement.clone();
    if let RequiredLawEvidence::ReferenceModel { minimum_depth, .. } = &mut deeper {
        *minimum_depth = 100;
    }
    let mut wrong_domain = requirement;
    if let RequiredLawEvidence::ReferenceModel { model_digest, .. } = &mut wrong_domain {
        *model_digest = "sha256:wrong-domain".into();
    }
    for requirement in [
        deeper,
        wrong_domain,
        lean_requirement(),
        RequiredLawEvidence::VerifiedLowering,
    ] {
        let rejected = policy(&laws, "calculator.divide.nonzero", requirement);
        let report = strict::derive(&revision, &laws, &rejected, &[]).unwrap();
        assert_code(
            strict::require(&report, &revision, &laws, &rejected, &[]),
            "SPX-LW130",
        );
    }
}

#[test]
fn strict_law_source_drift_and_policy_substitution_refuse_prior_receipts() {
    let fixture = Fixture::new("strict-law-drift");
    let base = revision(&fixture);
    let laws = LawSet::derive(&base, "checked-v1", vec![architecture_module()]).unwrap();
    let selected = policy(
        &laws,
        "calculator.architecture",
        RequiredLawEvidence::CompilerStatic,
    );
    let report = strict::derive(&base, &laws, &selected, &[]).unwrap();
    let alternate = policy(
        &laws,
        "calculator.architecture",
        RequiredLawEvidence::VerifiedLowering,
    );
    assert_code(
        strict::require(&report, &base, &laws, &alternate, &[]),
        "SPX-LW104",
    );
    patch_core(&fixture, "value < 0", "value <= 0");
    let next = revision(&fixture);
    let next_laws = LawSet::derive(&next, "checked-v1", vec![architecture_module()]).unwrap();
    assert_code(
        strict::require(&report, &next, &next_laws, &selected, &[]),
        "SPX-LW104",
    );
    let candidate = ProjectCandidate::open(next.clone(), next.project_revision()).unwrap();
    assert_code(
        candidate.strict_law_assurance(candidate.candidate_digest(), &next_laws, &selected, &[]),
        "SPX-LW104",
    );
}

#[test]
fn strict_law_publication_binds_report_and_policy_before_active_pivot() {
    use semaprax::assurance_manifest::law_set::protected::{
        ProtectedLawBaseline, ProtectedLawReview, SpecificationChangeApproval,
        SpecificationChangeAuthority,
    };
    use semaprax::project::{
        apply_strict_law_publication, prepare_strict_law_publication, SemanticChange,
        StrictCandidateLawInputs,
    };
    struct Host;
    impl SpecificationChangeAuthority for Host {
        fn approve_specification_change(&mut self, _: &ProtectedLawReview) -> bool {
            true
        }
    }
    let fixture = Fixture::new("strict-law-publication");
    let paths = fixture.path().join("paths.json");
    std::fs::write(&paths,concat!(r#"{"schema":"semaprax.workspace-semantic-path-set.v1","files":[{"path":"src/app.spx"},{"path":"src/core.spx"},{"path":"src/tests.spx"}]}"#,"\n")).unwrap();
    semaprax::semantic_workspace::initialize(fixture.path(), &paths).unwrap();
    let base = revision(&fixture);
    let baseline = LawSet::derive(&base, "checked-v1", vec![architecture_module()]).unwrap();
    let selected = policy(
        &baseline,
        "calculator.architecture",
        RequiredLawEvidence::CompilerStatic,
    );
    let protection = ProtectedLawBaseline::new(&base, baseline, vec![]).unwrap();
    let root = ProjectCandidate::open(base.clone(), base.project_revision()).unwrap();
    let change=SemanticChange::new(base.project_revision(),&serde_json::json!({"kind":"change_function_signature","target":"calculator.add","append_parameters":[{"name":"unused","type":"i64","argument":{"kind":"i64","value":0}}]})).unwrap();
    let candidate = root.apply(root.candidate_digest(), &change).unwrap();
    let laws = LawSet::derive(
        candidate.revision(),
        "checked-v1",
        vec![architecture_module()],
    )
    .unwrap();
    let intent = candidate.protected_law_review(&protection, &laws).unwrap();
    let approval = SpecificationChangeApproval::request(&intent, &mut Host).unwrap();
    let inputs = StrictCandidateLawInputs {
        protection: &protection,
        policy: &selected,
        laws: &laws,
        proofs: &[],
        native_proofs: &[],
        specification_approval: Some(&approval),
    };
    let workspace = semaprax::workspace_graph::snapshot(fixture.path(), "calculator.app")
        .unwrap()
        .workspace_revision()
        .to_owned();
    let active = fixture.path().join(".semaprax-workspace/ACTIVE");
    let before = std::fs::read(&active).unwrap();
    let proposal = prepare_strict_law_publication(
        &candidate,
        &inputs,
        candidate.candidate_digest(),
        fixture.path(),
        &fixture.manifest(),
        &workspace,
    )
    .unwrap();
    assert_eq!(std::fs::read(&active).unwrap(), before);
    let forged = proposal.to_json().replace(
        "\"publication_authority\":false",
        "\"publication_authority\":true",
    );
    assert_code(
        apply_strict_law_publication(
            &candidate,
            &inputs,
            candidate.candidate_digest(),
            fixture.path(),
            &fixture.manifest(),
            &workspace,
            forged.as_bytes(),
        ),
        "SPX-LW104",
    );
    assert_eq!(std::fs::read(&active).unwrap(), before);
    apply_strict_law_publication(
        &candidate,
        &inputs,
        candidate.candidate_digest(),
        fixture.path(),
        &fixture.manifest(),
        &workspace,
        proposal.to_json().as_bytes(),
    )
    .unwrap();
    assert_ne!(std::fs::read(&active).unwrap(), before);
}

#[test]
fn strict_law_false_static_claim_cannot_be_repaired_with_success_metadata() {
    let fixture = Fixture::new("strict-law-false-claim");
    let base = revision(&fixture);
    let laws = LawSet::derive(&base, "checked-v1", vec![architecture_module()]).unwrap();
    let selected = policy(
        &laws,
        "calculator.architecture",
        RequiredLawEvidence::CompilerStatic,
    );
    patch_core(&fixture, "value < 0", "divide(value, 1) < 0");
    let next = revision(&fixture);
    let laws = LawSet::derive(&next, "checked-v1", vec![architecture_module()]).unwrap();
    let report = strict::derive(&next, &laws, &selected, &[]).unwrap();
    assert_code(
        strict::require(&report, &next, &laws, &selected, &[]),
        "SPX-LW130",
    );
    assert_eq!(wire(&report)["accepted"], false);
}

#[test]
fn strict_delta_holds_exact_reports_and_keeps_failures_visible() {
    use workflow::StrictSnapshot;
    let fixture = Fixture::new("strict-delta");
    let current = revision(&fixture);
    let mut group = architecture_module();
    let template = group.laws[0].clone();
    let mut requirements = BTreeMap::new();
    group.laws = (0..100)
        .map(|index| {
            let mut law = template.clone();
            law.law_id = format!("calculator.architecture{index:03}");
            if let LawSelector::ForbidReaches { claim_id, .. } = &mut law.selector {
                *claim_id = format!("claim-{index}");
            }
            requirements.insert(law.law_id.clone(), RequiredLawEvidence::CompilerStatic);
            law
        })
        .collect();
    let set = LawSet::derive(&current, "checked-v1", vec![group.clone()]).unwrap();
    let policy = StrictLawPolicy::new(set.clone(), requirements).unwrap();
    let capture = |laws: &LawSet| {
        let report = strict::derive(&current, laws, &policy, &[]).unwrap();
        StrictSnapshot::capture(&report, &current, laws, &policy, &[], &[]).unwrap()
    };
    let base = capture(&set);
    let unchanged = wire(
        &base
            .changes_from(&base, base.id(), base.id(), 0, 1, 4096)
            .unwrap(),
    );
    assert_eq!(unchanged["unchanged"], 100);
    assert_eq!(unchanged["accepted"], true);
    group.laws.truncate(98);
    let changed = LawSet::derive(&current, "checked-v1", vec![group]).unwrap();
    let now = capture(&changed);
    let first = wire(
        &now.changes_from(&base, base.id(), now.id(), 0, 1, 4096)
            .unwrap(),
    );
    let last = wire(
        &now.changes_from(&base, base.id(), now.id(), 1, 1, 4096)
            .unwrap(),
    );
    assert_eq!(first["counts"]["required"], 100);
    assert_eq!(first["counts"]["satisfied"], 98);
    assert_eq!(first["omitted"], 1);
    assert_eq!(first["next_offset"], 1);
    assert_eq!(first["accepted"], false);
    assert_eq!(last["accepted"], false);
    assert_eq!(last["changes"][0]["law_id"], "calculator.architecture099");
    assert_eq!(last["next_offset"], Value::Null);
    let repaired = wire(
        &base
            .changes_from(&now, now.id(), base.id(), 0, 2, 4096)
            .unwrap(),
    );
    assert_eq!(repaired["changes"][0]["change"], "resolved");
    assert_code(
        now.changes_from(&base, now.id(), now.id(), 0, 2, 4096),
        "SPX-LW104",
    );
    assert_code(
        now.changes_from(&base, base.id(), now.id(), 0, 2, 256),
        "SPX-LW130",
    );
    assert_code(
        now.changes_from(&base, base.id(), now.id(), 3, 2, 4096),
        "SPX-LW130",
    );
    assert!(StrictSnapshot::capture("{}", &current, &changed, &policy, &[], &[]).is_err());
}

#[test]
fn strict_delta_expands_the_bound_scalar_without_unrelated_bodies() {
    let f = Fixture::new("delta-scalar");
    let rev = revision(&f);
    let set = LawSet::derive(&rev, "checked-v1", vec![module()]).unwrap();
    let law = "calculator.divide.nonzero";
    let p = policy(&set, law, RequiredLawEvidence::CompilerStatic);
    let report = strict::derive(&rev, &set, &p, &[]).unwrap();
    let state = workflow::StrictSnapshot::capture(&report, &rev, &set, &p, &[], &[]).unwrap();
    let detail = state.expand(&rev, &set, state.id(), law, 4096).unwrap();
    assert_eq!(wire(&detail)["goal"]["bindings"][1]["type"], "i64");
    assert_eq!(wire(&detail)["goal"]["predicate"], "right != 0");
    assert!(!detail.contains("left / right"));
    assert_code(state.expand(&rev, &set, "stale", law, 4096), "SPX-LW104");
    let other = policy(&set, law, RequiredLawEvidence::SmtSource);
    assert_code(state.require_current(&rev, &set, &other), "SPX-LW104");
}

#[test]
#[ignore = "measure five real helper edits at each of six densities"]
fn strict_delta_five_edit_trace() {
    let mut trace = Vec::new();
    for density in [1, 2, 10, 25, 50, 100] {
        let f = Fixture::new("delta-edits");
        let current = revision(&f);
        let mut group = architecture_module();
        let mut requirements = BTreeMap::new();
        let template = group.laws[0].clone();
        group.laws = (0..100)
            .map(|i| {
                let mut def = template.clone();
                def.law_id = format!("calculator.reach{i:03}");
                if let LawSelector::ForbidReaches { claim_id, to, .. } = &mut def.selector {
                    *claim_id = format!("rule-{i}");
                    if i >= density {
                        *to = "calculator.multiply".into();
                    }
                }
                requirements.insert(def.law_id.clone(), RequiredLawEvidence::CompilerStatic);
                def
            })
            .collect();
        let baseline = LawSet::derive(&current, "checked-v1", vec![group.clone()]).unwrap();
        let policy = StrictLawPolicy::new(baseline.clone(), requirements).unwrap();
        let initial = strict::derive(&current, &baseline, &policy, &[]).unwrap();
        let mut held =
            workflow::StrictSnapshot::capture(&initial, &current, &baseline, &policy, &[], &[])
                .unwrap();
        let original = std::fs::read_to_string(f.source("src/core.spx")).unwrap();
        let mut retained = wire(&held.full_verdicts(held.id(), 65536).unwrap())["rows"].clone();
        let mut prior = BTreeMap::new();
        for row in wire(&initial)["laws"].as_array().unwrap() {
            prior.insert(
                row["law_id"].as_str().unwrap().to_string(),
                row["satisfied"].clone(),
            );
        }
        for (index, body) in [
            "divide(value, 1) < 0",
            "divide(value, 2) < 0",
            "value < 0",
            "divide(value, 3) < 0",
            "value < 0",
        ]
        .into_iter()
        .enumerate()
        {
            f.0.write_source("src/core.spx", &original.replace("value < 0", body));
            let rev = revision(&f);
            let laws = LawSet::derive(&rev, "checked-v1", vec![group.clone()]).unwrap();
            let report = strict::derive(&rev, &laws, &policy, &[]).unwrap();
            let cold = wire(&report);
            let now =
                workflow::StrictSnapshot::capture(&report, &rev, &laws, &policy, &[], &[]).unwrap();
            assert_eq!(cold["accepted"], body == "value < 0");
            let mut ordinary = Vec::new();
            for offset in [0, 50] {
                ordinary.push(
                    workflow::strict_summary(
                        &report,
                        &rev,
                        &laws,
                        &policy,
                        &[],
                        &[],
                        offset,
                        50,
                        65536,
                    )
                    .unwrap(),
                );
            }
            let mut delta = Vec::new();
            let mut offset = 0;
            loop {
                let page = now
                    .changes_from(&held, held.id(), now.id(), offset, 50, 65536)
                    .unwrap();
                let doc = wire(&page);
                assert_eq!(doc["accepted"], cold["accepted"]);
                assert_eq!(doc["counts"], cold["counts"]);
                for row in doc["changes"].as_array().unwrap() {
                    prior.insert(
                        row["law_id"].as_str().unwrap().to_owned(),
                        row["current"]["satisfied"].clone(),
                    );
                }
                delta.push(page);
                let Some(next) = doc["next_offset"].as_u64() else {
                    break;
                };
                offset = next as usize;
            }
            for row in cold["laws"].as_array().unwrap() {
                assert_eq!(prior[row["law_id"].as_str().unwrap()], row["satisfied"]);
            }
            if cold["accepted"] == false {
                ordinary.push(
                    workflow::strict_detail(
                        &report,
                        &rev,
                        &laws,
                        &policy,
                        &[],
                        &[],
                        "calculator.reach000",
                        65536,
                    )
                    .unwrap(),
                );
                delta.push(
                    now.expand(&rev, &laws, now.id(), "calculator.reach000", 65536)
                        .unwrap(),
                );
            }
            let update = now.update_from(&held, held.id(), now.id(), 65536).unwrap();
            let received = wire(&update);
            assert_eq!(received["accepted"], cold["accepted"]);
            assert_eq!(received["counts"], cold["counts"]);
            assert_eq!(received["omitted"], 0);
            if index == 0 && density == 100 {
                assert_eq!(received["mode"], "replace");
            }
            if density == 1 || index == 1 {
                assert_eq!(received["mode"], "patch");
            }
            if received["mode"] == "replace" {
                retained = received["rows"].clone();
            } else {
                for id in received["removed"].as_array().unwrap() {
                    retained
                        .as_object_mut()
                        .unwrap()
                        .remove(id.as_str().unwrap());
                }
                for (id, row) in received["rows"].as_object().unwrap() {
                    retained[id] = row.clone();
                }
            }
            assert_eq!(
                retained,
                wire(&now.full_verdicts(now.id(), 65536).unwrap())["rows"]
            );
            for row in cold["laws"].as_array().unwrap() {
                let key = row["law_id"].as_str().unwrap();
                for (i, column) in ["satisfied", "failure", "obligation_id"].iter().enumerate() {
                    assert_eq!(retained[key][i], row[*column]);
                }
            }
            assert_code(
                now.update_from(&held, "wrong", now.id(), 65536),
                "SPX-LW104",
            );
            assert_code(
                now.update_from(&held, held.id(), now.id(), update.len() - 1),
                "SPX-LW130",
            );
            assert_eq!(
                now.update_from(&held, held.id(), now.id(), update.len())
                    .unwrap(),
                update
            );
            if std::env::var_os("SEMAPRAX_PRINT_UPDATE_TRACE").is_some() {
                println!(
                    "UPDATE_TRACE {}",
                    serde_json::json!({"density":density,"index":index,"update":update})
                );
            }
            trace.push(serde_json::json!({"density":density,"index":index,"accepted":cold["accepted"],"ordinary":ordinary,"delta":delta}));
            held = now;
        }
    }
    if std::env::var_os("SEMAPRAX_PRINT_DELTA_TRACE").is_some() {
        for row in trace {
            println!("DELTA_TRACE {row}");
        }
    }
}
