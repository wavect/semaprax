//! LAW-01 protected-inventory and independent replay regressions.
use super::*;
use semaprax::assurance_manifest::law_set::strict::{RequiredLawEvidence, StrictLawPolicy};
use semaprax::assurance_manifest::law_set::work_inventory;
use semaprax::assurance_manifest::law_set::{
    self as laws, ContractKind, EvidenceRequirement, LawDefinition, LawModule, LawPolicy,
    LawSelector, LawSet, ModelKind,
};
use semaprax::assurance_manifest::modular_law::cache::ProofTaskCache;

use crate::law_fixture::module;

fn inventory(fixture: &Fixture, modules: Vec<LawModule>) -> LawSet {
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        LawSet::derive(&snapshot.retain_revision(), "checked-v1", modules)
    })
    .unwrap()
}
fn report(fixture: &Fixture, candidate: &LawSet, policy: &LawPolicy) -> Value {
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        let revision = snapshot.retain_revision();
        let document = laws::derive_report(&revision, candidate, policy)?;
        laws::verify_report(&document, &revision, candidate, policy)?;
        Ok(wire(&document)["payload"].clone())
    })
    .unwrap()
}
fn patch_core(fixture: &Fixture, old: &str, new: &str) {
    let path = fixture.source("src/core.spx");
    let source = std::fs::read_to_string(&path).unwrap();
    assert!(source.contains(old));
    std::fs::write(path, source.replace(old, new)).unwrap();
}
#[test]
fn inventory_replays_and_existing_project_report_is_unchanged() {
    let fixture = Fixture::new("laws-roundtrip");
    let original = generate(&fixture.manifest(), &Default::default()).unwrap();
    let set = inventory(&fixture, vec![module()]);
    let policy = LawPolicy::strict(set.clone()).unwrap();
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        let revision = snapshot.retain_revision();
        assert_eq!(
            LawSet::replay(&revision, "checked-v1", set.to_json())?.to_json(),
            set.to_json()
        );
        let document = laws::derive_report(&revision, &set, &policy)?;
        laws::require_satisfied(&document, &revision, &set, &policy)?;
        Ok(())
    })
    .unwrap();
    let result = report(&fixture, &set, &policy);
    assert_eq!(
        result["counts"],
        serde_json::json!({"required":1,"covered":1,"missing":0,"unsupported":0,"open":0})
    );
    assert_eq!(
        generate(&fixture.manifest(), &Default::default()).unwrap(),
        original
    );
}
#[test]
fn proof_work_inventory_distinguishes_unproved_and_missing_without_cache_authority() {
    let fixture = Fixture::new("laws-work-inventory");
    let baseline = inventory(&fixture, vec![module()]);
    let policy = StrictLawPolicy::new(
        baseline.clone(),
        std::collections::BTreeMap::from([(
            "calculator.divide.nonzero".into(),
            RequiredLawEvidence::CompilerStatic,
        )]),
    )
    .unwrap();
    let cache = ProofTaskCache::for_project(fixture.path()).unwrap();
    for (candidate, outcome, missing, inconclusive) in [
        (baseline.clone(), "inconclusive", 0, 1),
        (inventory(&fixture, vec![]), "missing", 1, 0),
    ] {
        with_authenticated_project(&fixture.manifest(), |snapshot| {
            let report = work_inventory::derive(
                &snapshot.retain_revision(),
                &candidate,
                &policy,
                &[],
                &[],
                &cache,
            )?;
            let parsed = wire(&report);
            assert_eq!(parsed["counts"]["missing"], missing);
            assert_eq!(parsed["counts"]["inconclusive"], inconclusive);
            assert_eq!(parsed["counts"]["fresh"], 0);
            assert_eq!(parsed["laws"][0]["outcome"], outcome);
            assert_eq!(parsed["laws"][0]["strict_satisfied"], false);
            Ok(())
        })
        .unwrap();
    }
}
#[test]
fn proof_work_inventory_reports_unsupported_dynamic_claim_separately() {
    let fixture = Fixture::new("laws-work-unsupported");
    let manifest = r#"schema = "semaprax.manifest.v1"

[package]
name = "fixture"
version = "0.1.0"

[modules]
entry = "fixture.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["fixture.tests"]

[exports]
web = ["fixture.public"]
"#;
    std::fs::write(fixture.manifest(), manifest).unwrap();
    for (path, source) in [
        (
            "src/app.spx",
            "module fixture.app;\n@id(\"fixture.increment\") fn increment(value:i64)->i64 { value + 1 }\n@id(\"fixture.decrement\") fn decrement(value:i64)->i64 { value - 1 }\n@id(\"fixture.main\") fn main()->i64 { let callback=if true{decrement}else{increment}; callback(41) }\n@id(\"fixture.public\") fn published()->i64 { 0 }\n",
        ),
        (
            "src/tests.spx",
            "module fixture.tests; @id(\"fixture.tests.main\") fn main()->i64{0}",
        ),
    ] {
        let parsed = semaprax::parse(source, path).unwrap();
        std::fs::write(fixture.source(path), semaprax::format::canonical(&parsed)).unwrap();
    }
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        let revision = snapshot.retain_revision();
        let declared = LawModule {
            module_id: "fixture.laws".into(),
            source_path: "src/app.spx".into(),
            assumptions: vec![],
            laws: vec![LawDefinition {
                law_id: "fixture.no-dynamic-path".into(),
                selector: LawSelector::ForbidReaches {
                    claim_id: "no-dynamic-path".into(),
                    from: "fixture.main".into(),
                    to: "fixture.public".into(),
                },
                assumption_ids: vec![],
                requires_laws: vec![],
                evidence: EvidenceRequirement::CompilerProved,
            }],
        };
        let laws = LawSet::derive(&revision, "checked-v1", vec![declared])?;
        let policy = StrictLawPolicy::new(
            laws.clone(),
            std::collections::BTreeMap::from([(
                "fixture.no-dynamic-path".into(),
                RequiredLawEvidence::CompilerStatic,
            )]),
        )?;
        let cache = ProofTaskCache::for_project(fixture.path())?;
        let report = work_inventory::derive(&revision, &laws, &policy, &[], &[], &cache)?;
        let parsed = wire(&report);
        assert_eq!(parsed["counts"]["unsupported"], 1);
        assert_eq!(parsed["counts"]["inconclusive"], 0);
        assert_eq!(parsed["laws"][0]["outcome"], "unsupported");
        assert_eq!(
            parsed["laws"][0]["reason"],
            "architecture_claim_unevaluable"
        );
        assert_eq!(parsed["laws"][0]["strict_satisfied"], false);
        Ok(())
    })
    .unwrap();
}
#[test]
fn formatting_and_unrelated_display_rename_preserve_identity_and_semantics() {
    let fixture = Fixture::new("laws-format");
    let baseline = inventory(&fixture, vec![module()]);
    patch_core(&fixture, "right != 0", "right  !=  0");
    let core = fixture.source("src/core.spx");
    let parsed = semaprax::parse(&std::fs::read_to_string(&core).unwrap(), "src/core.spx").unwrap();
    std::fs::write(core, semaprax::format::canonical(&parsed)).unwrap();
    patch_core(&fixture, "fn is_negative", "fn negative_display");
    // Keep callers in the entry/test modules in sync with the display rename.
    for name in ["src/app.spx", "src/tests.spx"] {
        let path = fixture.source(name);
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("is_negative", "negative_display");
        std::fs::write(path, text).unwrap();
    }
    let mut declared = module();
    if let LawSelector::Contract { proposition, .. } = &mut declared.laws[0].selector {
        *proposition = "right  !=  0".into();
    }
    let candidate = inventory(&fixture, vec![declared]);
    assert_eq!(
        baseline.semantic_digest("calculator.divide.nonzero"),
        candidate.semantic_digest("calculator.divide.nonzero")
    );
    assert_eq!(
        report(&fixture, &candidate, &LawPolicy::strict(baseline).unwrap())["counts"]["covered"],
        1
    );
}
#[test]
fn clause_reordering_reassociates_exact_proposition_and_rejects_ambiguity() {
    let fixture = Fixture::new("laws-reorder");
    let baseline = inventory(&fixture, vec![module()]);
    let policy = LawPolicy::strict(baseline.clone()).unwrap();
    let old = report(&fixture, &baseline, &policy)["laws"][0]["obligation_id"].clone();
    patch_core(
        &fixture,
        "requires right != 0",
        "requires left >= 0\n    requires right != 0",
    );
    let candidate = inventory(&fixture, vec![module()]);
    let new = report(&fixture, &candidate, &policy);
    assert_eq!(new["counts"]["covered"], 1);
    assert_ne!(old, new["laws"][0]["obligation_id"]);
    patch_core(&fixture, "requires left >= 0", "requires right != 0");
    let candidate = inventory(&fixture, vec![module()]);
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        assert_code(
            laws::derive_report(&snapshot.retain_revision(), &candidate, &policy),
            "SPX-LW101",
        );
        Ok(())
    })
    .unwrap();
}
#[test]
fn law_clause_and_module_omissions_cannot_shrink_expected_inventory() {
    let fixture = Fixture::new("laws-delete");
    let baseline = inventory(&fixture, vec![module()]);
    let policy = LawPolicy::strict(baseline).unwrap();
    for modules in [
        vec![],
        vec![LawModule {
            laws: vec![],
            ..module()
        }],
    ] {
        let candidate = inventory(&fixture, modules);
        let result = report(&fixture, &candidate, &policy);
        assert_eq!(result["counts"]["required"], 1);
        assert_eq!(result["counts"]["missing"], 1);
        assert_eq!(result["accepted"], false);
        with_authenticated_project(&fixture.manifest(), |snapshot| {
            let revision = snapshot.retain_revision();
            let document = laws::derive_report(&revision, &candidate, &policy)?;
            assert_code(
                laws::require_satisfied(&document, &revision, &candidate, &policy),
                "SPX-LW106",
            );
            Ok(())
        })
        .unwrap();
    }
    patch_core(&fixture, "    requires right != 0\n", "");
    let candidate = inventory(&fixture, vec![module()]);
    assert_eq!(
        report(&fixture, &candidate, &policy)["counts"]["missing"],
        1
    );
}
#[test]
fn workflow_views_replay_full_inventory_and_keep_failure_verdict_across_pages() {
    let fixture = Fixture::new("laws-workflow-view");
    let baseline = inventory(&fixture, vec![module()]);
    let policy = LawPolicy::strict(baseline).unwrap();
    let candidate = inventory(&fixture, vec![]);
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        let revision = snapshot.retain_revision();
        let document = laws::derive_report(&revision, &candidate, &policy)?;
        let first = wire(&laws::workflow::summary(
            &document, &revision, &candidate, &policy, 0, 1, 8192,
        )?);
        assert_eq!(first["accepted"], false);
        assert_eq!(first["counts"]["required"], 1);
        assert_eq!(first["counts"]["missing"], 1);
        assert_eq!(first["laws"][0]["law_id"], "calculator.divide.nonzero");
        assert_eq!(first["laws"][0]["status"], "missing");
        let past_end = wire(&laws::workflow::summary(
            &document, &revision, &candidate, &policy, 1, 1, 8192,
        )?);
        assert_eq!(past_end["accepted"], false);
        assert_eq!(past_end["counts"], first["counts"]);
        assert_eq!(past_end["returned"], 0);
        let detail = wire(&laws::workflow::detail(
            &document,
            &revision,
            &candidate,
            &policy,
            "calculator.divide.nonzero",
            8192,
        )?);
        assert_eq!(detail["law"]["status"], "missing");
        assert_eq!(detail["repair_target"], "implementation_or_proof");
        assert_eq!(detail["specification_change_path"], "protected_law_review");
        assert_code(
            laws::workflow::summary(&document, &revision, &candidate, &policy, 0, 0, 8192),
            "SPX-LW130",
        );
        let forged = document.replace("law_definition_missing", "required_evidence_available");
        assert_code(
            laws::workflow::detail(
                &forged,
                &revision,
                &candidate,
                &policy,
                "calculator.divide.nonzero",
                8192,
            ),
            "SPX-LW101",
        );
        Ok(())
    })
    .unwrap();
}
#[test]
fn semantic_changes_and_alias_retargeting_are_refused_by_protected_baseline() {
    let fixture = Fixture::new("laws-retarget");
    let baseline = inventory(&fixture, vec![module()]);
    let policy = LawPolicy::strict(baseline.clone()).unwrap();
    for selector in [
        LawSelector::Contract {
            declaration_id: "calculator.divide".into(),
            clause: ContractKind::Precondition,
            proposition: "right > 0".into(),
        },
        LawSelector::Contract {
            declaration_id: "calculator.add".into(),
            clause: ContractKind::Precondition,
            proposition: "right != 0".into(),
        },
    ] {
        let mut changed = module();
        changed.laws[0].selector = selector;
        let candidate = inventory(&fixture, vec![changed]);
        assert_ne!(
            baseline.semantic_digest("calculator.divide.nonzero"),
            candidate.semantic_digest("calculator.divide.nonzero")
        );
        with_authenticated_project(&fixture.manifest(), |snapshot| {
            assert_code(
                laws::derive_report(&snapshot.retain_revision(), &candidate, &policy),
                "SPX-LW104",
            );
            Ok(())
        })
        .unwrap();
    }
}
#[test]
fn duplicates_dangling_dependencies_cycles_and_capacity_fail_closed() {
    let fixture = Fixture::new("laws-invalid");
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        let revision = snapshot.retain_revision();
        let mut second = module();
        second.module_id = "other.laws".into();
        second.source_path = "src/app.spx".into();
        assert_code(
            LawSet::derive(&revision, "checked-v1", vec![module(), second]),
            "SPX-LW101",
        );
        for (dependencies, assumptions) in [
            (vec!["missing".into()], vec![]),
            (vec!["calculator.divide.nonzero".into()], vec![]),
            (vec![], vec!["undeclared".into()]),
        ] {
            let mut invalid = module();
            invalid.laws[0].requires_laws = dependencies;
            invalid.laws[0].assumption_ids = assumptions;
            assert_code(
                LawSet::derive(&revision, "checked-v1", vec![invalid]),
                "SPX-LW101",
            );
        }
        assert_code(
            LawSet::derive(
                &revision,
                "checked-v1",
                vec![module(); laws::MAX_MODULES + 1],
            ),
            "SPX-LW102",
        );
        assert_code(
            LawSet::replay(&revision, "checked-v1", &" ".repeat(laws::MAX_BYTES + 1)),
            "SPX-LW102",
        );
        Ok(())
    })
    .unwrap();
}
#[test]
fn malformed_unknown_duplicate_and_stale_wire_and_empty_success_are_refused() {
    let fixture = Fixture::new("laws-wire");
    let set = inventory(&fixture, vec![module()]);
    let policy = LawPolicy::strict(set.clone()).unwrap();
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        let revision = snapshot.retain_revision();
        for document in [
            set.to_json()
                .replace("\"kind\":\"contract\"", "\"kind\":\"assert_string\""),
            set.to_json().replacen("{", "{\"extra\":0,", 1),
            set.to_json()
                .replacen("\"schema\":", "\"schema\":\"duplicate\",\"schema\":", 1),
        ] {
            assert_code(
                LawSet::replay(&revision, "checked-v1", &document),
                "SPX-LW101",
            );
        }
        assert_code(
            LawSet::replay(&revision, "other-profile", set.to_json()),
            "SPX-LW104",
        );
        assert_code(
            laws::verify_report("{\"accepted\":true,\"laws\":[]}", &revision, &set, &policy),
            "SPX-LW101",
        );
        Ok(())
    })
    .unwrap();
    patch_core(&fixture, "left + right", "left - right");
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        assert_code(
            LawSet::replay(&snapshot.retain_revision(), "checked-v1", set.to_json()),
            "SPX-LW104",
        );
        Ok(())
    })
    .unwrap();
}
#[test]
fn strict_empty_policy_and_deliberate_empty_baseline_are_distinct() {
    let fixture = Fixture::new("laws-empty");
    let empty = inventory(&fixture, vec![]);
    assert_code(LawPolicy::strict(empty.clone()), "SPX-LW105");
    let policy = LawPolicy::deliberate_empty(empty.clone()).unwrap();
    assert_eq!(report(&fixture, &empty, &policy)["accepted"], true);
    assert_code(
        LawPolicy::deliberate_empty(inventory(&fixture, vec![module()])),
        "SPX-LW105",
    );
}
#[test]
fn architecture_and_existing_model_properties_use_existing_evidence_owners() {
    let fixture = Fixture::new("laws-kinds");
    let mut declared = module();
    declared.laws.push(LawDefinition {
        law_id: "calculator.architecture".into(),
        selector: LawSelector::ForbidReaches {
            claim_id: "no-divide".into(),
            from: "calculator.is-negative".into(),
            to: "calculator.divide".into(),
        },
        assumption_ids: vec![],
        requires_laws: vec![],
        evidence: EvidenceRequirement::CompilerProved,
    });
    declared.laws.push(LawDefinition {
        law_id: "model.handle".into(),
        selector: LawSelector::ModelProperty {
            model: ModelKind::Handle,
            property: "discharged_exactly_once".into(),
        },
        assumption_ids: vec![],
        requires_laws: vec![],
        evidence: EvidenceRequirement::ModelChecked,
    });
    declared.laws.push(LawDefinition {
        law_id: "model.authorization".into(),
        selector: LawSelector::ModelProperty {
            model: ModelKind::Authorization,
            property: "no_uncertain_redispatch".into(),
        },
        assumption_ids: vec![],
        requires_laws: vec![],
        evidence: EvidenceRequirement::ModelChecked,
    });
    let set = inventory(&fixture, vec![declared]);
    assert_eq!(
        report(&fixture, &set, &LawPolicy::strict(set.clone()).unwrap())["counts"]["covered"],
        4
    );
}
#[test]
fn missing_evidence_assumptions_and_dependencies_stay_open() {
    let fixture = Fixture::new("laws-open");
    let mut declared = module();
    declared.assumptions.push("environment.review".into());
    declared.laws[0]
        .assumption_ids
        .push("environment.review".into());
    let mut dependent = declared.laws[0].clone();
    dependent.law_id = "dependent".into();
    dependent.assumption_ids.clear();
    dependent
        .requires_laws
        .push("calculator.divide.nonzero".into());
    declared.laws.push(dependent);
    let mut proof = declared.laws[0].clone();
    proof.law_id = "proof".into();
    proof.assumption_ids.clear();
    proof.evidence = EvidenceRequirement::TheoremProved;
    declared.laws.push(proof);
    let set = inventory(&fixture, vec![declared]);
    let result = report(&fixture, &set, &LawPolicy::strict(set.clone()).unwrap());
    assert_eq!(result["counts"]["open"], 3);
    assert_eq!(result["counts"]["covered"], 0);
}

#[test]
fn dependency_waves_match_the_scan_for_four_law_dags_and_all_selections() {
    use laws::dependency_index::{DependencyIndex, DependencyRow, SCHEMA};
    use std::collections::{BTreeMap, BTreeSet};

    // Topological and lexical order deliberately disagree. An early unlock
    // must not jump ahead of a ready sibling in the same round.
    let names = ["c", "a", "d", "b"];
    let mut index = DependencyIndex {
        schema: SCHEMA.into(),
        proof_profile: "checked-v1".into(),
        project_revision: String::new(),
        program_root: String::new(),
        laws: BTreeMap::new(),
    };
    let row = |requires_laws| DependencyRow {
        semantic_digest: String::new(),
        logical_digest: String::new(),
        assumption_ids: vec![],
        requires_laws,
    };
    for edges in 0..64 {
        let mut edge = 0;
        for (i, &name) in names.iter().enumerate() {
            let mut required = vec![];
            for &prior in &names[..i] {
                if edges & (1 << edge) != 0 {
                    required.push(prior.to_owned());
                }
                edge += 1;
            }
            index.laws.insert(name.into(), row(required));
        }
        for mask in 1..16 {
            let selected: Vec<_> = names
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, name)| (*name).to_owned())
                .collect();
            let mut pending = selected.iter().cloned().collect::<BTreeSet<_>>();
            for &name in names.iter().rev() {
                if pending.contains(name) {
                    pending.extend(index.laws[name].requires_laws.iter().cloned());
                }
            }
            let mut expected = Vec::new();
            while !pending.is_empty() {
                let ready: Vec<_> = pending
                    .iter()
                    .filter(|id| {
                        index.laws[*id]
                            .requires_laws
                            .iter()
                            .all(|p| expected.contains(p))
                    })
                    .cloned()
                    .collect();
                assert!(!ready.is_empty());
                for id in ready {
                    pending.remove(&id);
                    expected.push(id);
                }
            }
            assert_eq!(index.ordered_closure(&selected).unwrap(), expected);
        }
    }

    index.laws.clear();
    let chain: Vec<_> = (0..laws::MAX_LAWS).map(|i| format!("law{i:04}")).collect();
    for (i, id) in chain.iter().enumerate() {
        index
            .laws
            .insert(id.clone(), row(chain[i.saturating_sub(1)..i].to_vec()));
    }
    let last = chain.last().unwrap().clone();
    assert_eq!(
        index.ordered_closure(std::slice::from_ref(&last)).unwrap(),
        chain
    );
    index
        .laws
        .get_mut(&chain[0])
        .unwrap()
        .requires_laws
        .push(last.clone());
    assert!(index.ordered_closure(&[last]).is_err());
}

#[test]
fn native_dependency_index_tracks_assumptions_prerequisites_and_profile() {
    let fixture = Fixture::new("laws-dependency-index");
    let mut declared = module();
    declared.assumptions.push("environment.review".into());
    declared.laws[0]
        .assumption_ids
        .push("environment.review".into());
    let mut dependent = declared.laws[0].clone();
    dependent.law_id = "calculator.dependent".into();
    dependent.assumption_ids.clear();
    dependent.requires_laws = vec!["calculator.divide.nonzero".into()];
    let mut independent = declared.laws[0].clone();
    independent.law_id = "calculator.independent".into();
    independent.assumption_ids.clear();
    declared.laws.extend([dependent, independent]);

    let baseline = inventory(&fixture, vec![declared.clone()]);
    let first = laws::dependency_index::derive(&baseline).unwrap();
    assert_eq!(
        first.to_json().unwrap(),
        laws::dependency_index::derive(&baseline)
            .unwrap()
            .to_json()
            .unwrap()
    );
    assert_eq!(first.laws.len(), 3);
    assert_eq!(
        first
            .ordered_closure(&[
                "calculator.dependent".into(),
                "calculator.independent".into()
            ])
            .unwrap(),
        [
            "calculator.divide.nonzero",
            "calculator.independent",
            "calculator.dependent",
        ]
    );
    let mut missing_edge = first.clone();
    missing_edge
        .laws
        .get_mut("calculator.dependent")
        .unwrap()
        .requires_laws
        .push("calculator.absent".into());
    assert!(missing_edge
        .ordered_closure(&["calculator.dependent".into()])
        .is_err());
    let mut cyclic_edge = first.clone();
    cyclic_edge
        .laws
        .get_mut("calculator.divide.nonzero")
        .unwrap()
        .requires_laws
        .push("calculator.dependent".into());
    assert!(cyclic_edge
        .ordered_closure(&["calculator.dependent".into()])
        .is_err());

    // Canonical formatting and an unrelated display rename change the
    // Project association, but not any checked law's logical dependencies.
    patch_core(&fixture, "right != 0", "right  !=  0");
    let core = fixture.source("src/core.spx");
    let parsed = semaprax::parse(&std::fs::read_to_string(&core).unwrap(), "src/core.spx").unwrap();
    std::fs::write(core, semaprax::format::canonical(&parsed)).unwrap();
    patch_core(&fixture, "fn is_negative", "fn negative_display");
    for name in ["src/app.spx", "src/tests.spx"] {
        let path = fixture.source(name);
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("is_negative", "negative_display");
        std::fs::write(path, text).unwrap();
    }
    let formatted = inventory(&fixture, vec![declared.clone()]);
    let second = laws::dependency_index::derive(&formatted).unwrap();
    assert_ne!(first.program_root, second.program_root);
    for id in first.laws.keys() {
        assert_eq!(first.logical_digest(id), second.logical_digest(id));
    }

    // A prerequisite statement mutation invalidates its dependent closure,
    // but leaves an independent law reusable.
    if let LawSelector::Contract { proposition, .. } = &mut declared.laws[0].selector {
        *proposition = "right > 0".into();
    }
    let changed =
        laws::dependency_index::derive(&inventory(&fixture, vec![declared.clone()])).unwrap();
    assert_ne!(
        second.logical_digest("calculator.divide.nonzero"),
        changed.logical_digest("calculator.divide.nonzero")
    );
    assert_ne!(
        second.logical_digest("calculator.dependent"),
        changed.logical_digest("calculator.dependent")
    );
    assert_eq!(
        second.logical_digest("calculator.independent"),
        changed.logical_digest("calculator.independent")
    );

    declared.assumptions[0] = "environment.revised".into();
    declared.laws[0].assumption_ids[0] = "environment.revised".into();
    let changed_assumption =
        laws::dependency_index::derive(&inventory(&fixture, vec![declared.clone()])).unwrap();
    assert_ne!(
        changed.logical_digest("calculator.divide.nonzero"),
        changed_assumption.logical_digest("calculator.divide.nonzero")
    );
    assert_ne!(
        changed.logical_digest("calculator.dependent"),
        changed_assumption.logical_digest("calculator.dependent")
    );
    assert_eq!(
        changed.logical_digest("calculator.independent"),
        changed_assumption.logical_digest("calculator.independent")
    );

    let changed_profile = with_authenticated_project(&fixture.manifest(), |snapshot| {
        LawSet::derive(&snapshot.retain_revision(), "checked-v2", vec![declared])
    })
    .unwrap();
    let changed_profile = laws::dependency_index::derive(&changed_profile).unwrap();
    for id in first.laws.keys() {
        assert_ne!(
            changed_assumption.logical_digest(id),
            changed_profile.logical_digest(id)
        );
    }
}

#[test]
fn removing_law_owner_from_project_sources_is_visible() {
    let fixture = Fixture::new("laws-source-removal");
    let mut declared = module();
    declared.source_path = "src/laws.spx".into();
    let manifest = fixture.manifest();
    let original = std::fs::read_to_string(&manifest).unwrap();
    let with_owner = original.replace("\"src/tests.spx\"", "\"src/laws.spx\", \"src/tests.spx\"");
    std::fs::write(&manifest, with_owner).unwrap();
    std::fs::write(fixture.source("src/laws.spx"), "module calculator.laws;\n\n@id(\"calculator.laws.marker\")\nfn marker() -> i64\n{\n    0\n}\n").unwrap();
    let baseline = inventory(&fixture, vec![declared.clone()]);
    let text = original;
    std::fs::write(manifest, text).unwrap();
    let candidate = inventory(&fixture, vec![declared]);
    let result = report(&fixture, &candidate, &LawPolicy::strict(baseline).unwrap());
    assert_eq!(result["counts"]["missing"], 1);
    assert_eq!(result["laws"][0]["reason"], "law_source_module_missing");
}

#[test]
fn unsupported_selectors_and_selector_injection_are_refused() {
    let fixture = Fixture::new("laws-selector-refusal");
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        for expression in [
            "check(right)",
            "true\n ensures false",
            "true\n requires false",
        ] {
            let mut declared = module();
            if let LawSelector::Contract { proposition, .. } = &mut declared.laws[0].selector {
                *proposition = expression.into();
            }
            assert_code(
                LawSet::derive(&snapshot.retain_revision(), "checked-v1", vec![declared]),
                "SPX-LW101",
            );
        }
        let mut declared = module();
        declared.laws[0].selector = LawSelector::ModelProperty {
            model: ModelKind::Handle,
            property: "arbitrary-assertion".into(),
        };
        assert_code(
            LawSet::derive(&snapshot.retain_revision(), "checked-v1", vec![declared]),
            "SPX-LW101",
        );
        Ok(())
    })
    .unwrap();
}

#[path = "protected_law.rs"]
mod protected_law;

#[path = "strict_law.rs"]
mod strict_law;

#[path = "installed_law.rs"]
mod installed_law;

#[path = "law14_adversarial.rs"]
mod law14_adversarial;

#[path = "structural_list_law.rs"]
mod structural_list_law;
