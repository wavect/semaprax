//! Retained two-module HIR identity planning for later modular law proofs.
use crate::image_project::ProjectFixture;

use semaprax::assurance_manifest::modular_law::{plan, Refusal};
use semaprax::project::with_authenticated_project;

struct Fixture {
    project: ProjectFixture,
}

impl Fixture {
    fn path(&self) -> &std::path::Path {
        self.project.path()
    }

    fn new(label: &str, core: &str, extra: &str) -> Self {
        Self::with_main(label, core, extra, "total(1)")
    }

    fn with_repeat(label: &str, core: &str, extra: &str) -> Self {
        Self::with_main(label, core, extra, "total(1) + repeat(1)")
    }

    fn with_main(label: &str, core: &str, extra: &str, main_body: &str) -> Self {
        let app = format!(
            "module accounting.app;\nuse function @id(\"accounting.base\") from accounting.core as base;\nuse function @id(\"accounting.tax\") from accounting.core as tax;\n@id(\"accounting.total\")\nfn total(value: i64) -> i64\n requires value >= 0\n requires value <= 100\n ensures result == value + 3\n{{ tax(base(value)) }}\n@id(\"accounting.main\") fn main() -> i64 {{ {main_body} }}\n{extra}"
        );
        let tests =
            "module accounting.tests;\n@id(\"accounting.tests.main\") fn main() -> i64 { 0 }\n";
        let manifest = "schema = \"semaprax.project.v8\"\nname = \"accounting-law\"\nversion = \"1.0.0\"\nprofile = \"owned-data-api.v1\"\nentry = \"accounting.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\nweb_exports = []\ntests = [\"accounting.tests\"]\n";
        let sources = [
            ("src/app.spx", app.as_str()),
            ("src/core.spx", core),
            ("src/tests.spx", tests),
        ];
        Self {
            project: ProjectFixture::from_sources(
                &format!("modular-law-{label}"),
                manifest,
                &sources,
            ),
        }
    }

    fn plan(&self) -> Result<semaprax::assurance_manifest::modular_law::Plan, Refusal> {
        let revision = self.project.revision();
        plan(&revision, "accounting.total")
    }

    fn rewrite_app(&self, change: impl FnOnce(String) -> String) {
        let path = self.path().join("src/app.spx");
        let changed = change(std::fs::read_to_string(&path).unwrap());
        self.project.write_source("src/app.spx", &changed);
    }
}

const REPEATED_CALLS: &str = "@id(\"accounting.repeat\")\nfn repeat(value: i64) -> i64\n requires value >= 0\n requires value <= 100\n ensures result == value + value + 2\n{ base(value) + base(value) }\n";

const CORE: &str = "module accounting.core;\n@id(\"accounting.base\")\nfn base(value: i64) -> i64\n requires value >= 0\n requires value <= 100\n ensures result == value + 1\n{ value + 1 }\n@id(\"accounting.tax\")\nfn tax(value: i64) -> i64\n requires value >= 1\n requires value <= 101\n ensures result == value + 2\n{ value + 2 }\n";

#[test]
fn three_function_two_module_summary_plan_is_topological_and_exact() {
    let fixture = Fixture::new("positive", CORE, "");
    let plan = fixture.plan().expect("linked direct pure calls");
    assert_eq!(
        plan.summaries
            .iter()
            .map(|row| row.declaration_id.as_str())
            .collect::<Vec<_>>(),
        ["accounting.base", "accounting.tax", "accounting.total"]
    );
    assert_eq!(plan.summaries[2].dependencies.len(), 2);
    assert_ne!(
        plan.summaries[2].dependencies[0].digest,
        plan.summaries[2].dependencies[1].digest
    );
}

#[test]
fn callee_change_stales_transitive_summary_but_unrelated_function_does_not() {
    let baseline = Fixture::new("baseline", CORE, "").plan().unwrap();
    let changed_core = CORE.replace("value + 2 }", "value + 3 }");
    let changed = Fixture::new("changed", &changed_core, "").plan().unwrap();
    assert_ne!(baseline.summaries[1].digest, changed.summaries[1].digest);
    assert_ne!(baseline.summaries[2].digest, changed.summaries[2].digest);
    let unrelated = Fixture::new(
        "unrelated",
        CORE,
        "@id(\"accounting.unrelated\") fn unrelated(value: i64) -> i64 { value }\n",
    )
    .plan()
    .unwrap();
    assert_eq!(baseline.summaries[2].digest, unrelated.summaries[2].digest);
    assert_ne!(baseline.project_revision, unrelated.project_revision);
}

#[test]
fn callee_precondition_and_summary_contract_changes_stale_caller_identity() {
    let baseline = Fixture::new("contract-baseline", CORE, "").plan().unwrap();
    for (label, index, core) in [
        (
            "changed-requires",
            0,
            CORE.replacen("requires value <= 100", "requires value <= 99", 1),
        ),
        (
            "changed-ensures",
            1,
            CORE.replace("ensures result == value + 2", "ensures result >= value + 2"),
        ),
    ] {
        let changed = Fixture::new(label, &core, "").plan().unwrap();
        assert_ne!(
            baseline.summaries[index].digest,
            changed.summaries[index].digest
        );
        assert_ne!(baseline.summaries[2].digest, changed.summaries[2].digest);
    }
}

#[test]
fn repeated_calls_have_distinct_resolved_occurrence_identities() {
    let fixture = Fixture::with_repeat("repeated", CORE, REPEATED_CALLS);
    let revision = fixture.project.revision();
    let plan = plan(&revision, "accounting.repeat").unwrap();
    let calls = &plan.summaries.last().unwrap().calls;
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].callee, "accounting.base");
    assert_eq!(calls[1].callee, "accounting.base");
    assert_ne!(calls[0].expression_id, calls[1].expression_id);
}

#[test]
#[ignore = "requires explicitly provisioned installed Z3"]
fn real_z3_proves_three_function_two_module_chain() {
    use semaprax::assurance_manifest::modular_law::prove::prove_postconditions;
    use semaprax::assurance_manifest::smt_discharge::{provision_from_env, RunLimits};
    let fixture = Fixture::new("z3-positive", CORE, "");
    let revision = fixture.project.revision();
    let solver = provision_from_env().expect("explicit installed Z3");
    let proof = prove_postconditions(
        &revision,
        "accounting.total",
        Some(&solver),
        &RunLimits::default(),
    )
    .expect("every transitive postcondition proved");
    assert_eq!(proof.clauses.len(), 3);
    assert_eq!(proof.clauses[2].declaration_id, "accounting.total");
}

#[test]
#[ignore = "requires explicitly provisioned installed Z3"]
fn real_z3_exposes_caller_precondition_witness() {
    use semaprax::assurance_manifest::modular_law::prove::{prove_postconditions, ProofFailure};
    use semaprax::assurance_manifest::smt_discharge::{
        provision_from_env, ModelValue, ReplayOutcome, RunLimits,
    };
    let core = CORE.replace("requires value <= 100", "requires value <= 99");
    let fixture = Fixture::new("z3-negative", &core, "");
    let revision = fixture.project.revision();
    let solver = provision_from_env().expect("explicit installed Z3");
    match prove_postconditions(
        &revision,
        "accounting.total",
        Some(&solver),
        &RunLimits::default(),
    ) {
        Err(ProofFailure::Counterexample {
            declaration_id,
            model,
            replay: ReplayOutcome::Trapped { .. },
            ..
        }) => {
            assert_eq!(declaration_id, "accounting.total");
            assert_eq!(model.get("value"), Some(&ModelValue::Int(100)));
        }
        other => panic!("expected checked caller witness: {other:?}"),
    }
}

#[test]
fn self_and_mutual_summary_cycles_refuse() {
    let self_call = CORE.replace("{ value + 1 }", "{ base(value) }");
    let fixture = Fixture::new("self-cycle", &self_call, "");
    assert_eq!(fixture.plan().unwrap_err().code(), "cyclic_summary");

    let mutual = CORE
        .replace("{ value + 1 }", "{ tax(value) }")
        .replace("{ value + 2 }", "{ base(value) }");
    let fixture = Fixture::new("mutual-cycle", &mutual, "");
    assert_eq!(fixture.plan().unwrap_err().code(), "cyclic_summary");
}

#[test]
fn dynamic_and_generic_summary_calls_refuse_before_solver_invocation() {
    let dynamic = Fixture::new("dynamic-refusal", CORE, "");
    dynamic.rewrite_app(|source| {
        source.replace(
            "    tax(base(value))",
            "    let callback = local; tax(callback(value))",
        )
    });
    dynamic.rewrite_app(|source| {
        source + "\n@id(\"accounting.local\") fn local(value: i64) -> i64 { value }\n"
    });
    assert_eq!(dynamic.plan().unwrap_err().code(), "dynamic_call");

    let generic = Fixture::new(
        "generic-refusal",
        CORE,
        "@id(\"accounting.identity\") fn identity<T>(value: T) -> T { value }\n",
    );
    generic.rewrite_app(|source| {
        source.replace(
            "    tax(base(value))",
            "    tax(identity<i64>(base(value)))",
        )
    });
    assert_eq!(generic.plan().unwrap_err().code(), "generic_function");
}

#[test]
fn foreign_summary_call_refuses_before_solver_invocation() {
    let fixture = Fixture::new("foreign-refusal", CORE, "");
    fixture.rewrite_app(|source| {
        source
            .replace(
                "@id(\"accounting.total\")",
                "@id(\"accounting.host\") interface Host permits {} { @id(\"accounting.echo\") import rust fn echo(value: i64) -> i64 effects {} failure infallible; }\n@id(\"accounting.total\")",
            )
            .replace("    tax(base(value))", "    echo(value)")
    });
    assert_eq!(fixture.plan().unwrap_err().code(), "foreign_call");
}

#[test]
fn admitted_environment_project_effectful_summary_refuses_before_solver_invocation() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("std/env/semaprax.toml");
    let revision = with_authenticated_project(&manifest, |snapshot| Ok(snapshot.retain_revision()))
        .expect("committed environment-io Project admits declared environment effects");
    assert_eq!(
        plan(&revision, "std.env.examples.inspect")
            .expect_err("effectful function cannot become a modular pure summary")
            .code(),
        "effectful_function"
    );
}

#[test]
#[ignore = "requires explicitly provisioned installed Z3"]
fn real_z3_repeated_calls_and_shadowed_value_are_capture_free() {
    use semaprax::assurance_manifest::modular_law::prove::prove_postconditions;
    use semaprax::assurance_manifest::smt_discharge::{provision_from_env, RunLimits};
    // `base` owns a local named `value`, the same as the caller parameter.
    // The linked value IDs must keep those two bindings separate.
    let core = CORE.replacen(
        "fn base(value: i64) -> i64\n requires value >= 0\n requires value <= 100\n ensures result == value + 1\n{ value + 1 }",
        "fn base(input: i64) -> i64\n requires input >= 0\n requires input <= 100\n ensures result == input + 1\n{ let value = input + 1; value }",
        1,
    );
    let fixture = Fixture::with_repeat("z3-shadow", &core, REPEATED_CALLS);
    let revision = fixture.project.revision();
    let solver = provision_from_env().expect("explicit installed Z3");
    let proof = prove_postconditions(
        &revision,
        "accounting.repeat",
        Some(&solver),
        &RunLimits::default(),
    )
    .expect("same authored name in caller and callee remains capture free");
    assert_eq!(proof.clauses.len(), 2);
    assert_eq!(proof.plan.summaries[1].calls.len(), 2);
}
#[test]
#[ignore = "requires explicitly provisioned installed Z3"]
fn real_z3_checked_summaries_compose_without_caller_body_inlining() {
    use semaprax::assurance_manifest::modular_law::summary::prove_straight_line;
    use semaprax::assurance_manifest::smt_discharge::{provision_from_env, RunLimits};
    let fixture = Fixture::new("z3-summary", CORE, "");
    let revision = fixture.project.revision();
    let solver = provision_from_env().expect("explicit installed Z3");
    let proof = prove_straight_line(
        &revision,
        "accounting.total",
        Some(&solver),
        &RunLimits::default(),
    )
    .expect("checked base/tax summaries compose for total");
    assert_eq!(proof.checked_callee_clauses.len(), 2);
    assert_eq!(proof.caller_precondition_scripts.len(), 6);
    assert_eq!(proof.caller_postcondition_scripts.len(), 1);
}

#[test]
#[ignore = "requires explicitly provisioned installed Z3"]
fn real_z3_repeated_summary_calls_have_distinct_stable_obligations() {
    use semaprax::assurance_manifest::modular_law::summary::prove_straight_line;
    use semaprax::assurance_manifest::smt_discharge::{provision_from_env, RunLimits};
    use std::collections::BTreeSet;
    let fixture = Fixture::with_repeat("summary-ids", CORE, REPEATED_CALLS);
    let revision = fixture.project.revision();
    let solver = provision_from_env().expect("explicit installed Z3");
    let proof = prove_straight_line(
        &revision,
        "accounting.repeat",
        Some(&solver),
        &RunLimits::default(),
    )
    .expect("checked repeated callee summaries compose");
    assert_eq!(proof.caller_precondition_obligation_ids.len(), 6);
    assert_eq!(
        proof
            .caller_precondition_obligation_ids
            .iter()
            .collect::<BTreeSet<_>>()
            .len(),
        6,
    );
    assert_eq!(proof.caller_postcondition_obligation_ids.len(), 1);
    assert!(proof
        .checked_callee_clauses
        .iter()
        .all(|clause| clause.obligation_id.starts_with("semaprax.obligation.v1:")));
}

#[test]
#[ignore = "requires explicitly provisioned installed Z3"]
fn real_z3_summary_use_refuses_a_weakened_callee_contract() {
    use semaprax::assurance_manifest::modular_law::summary::{prove_straight_line, ModularFailure};
    use semaprax::assurance_manifest::smt_discharge::{provision_from_env, RunLimits};
    let weak_tax = CORE.replace("ensures result == value + 2", "ensures result >= value + 2");
    let fixture = Fixture::new("z3-weak-summary", &weak_tax, "");
    let revision = fixture.project.revision();
    let solver = provision_from_env().expect("explicit installed Z3");
    let outcome = prove_straight_line(
        &revision,
        "accounting.total",
        Some(&solver),
        &RunLimits::default(),
    );
    assert!(
        matches!(outcome, Err(ModularFailure::Postcondition { .. })),
        "{outcome:?}"
    );
}

#[test]
#[ignore = "requires explicitly provisioned installed Z3"]
fn real_z3_summary_certificate_replays_and_classifies_dependency_drift() {
    use semaprax::assurance_manifest::modular_law::certificate::{
        classify_drift, export, replay, Drift, ReplayFailure,
    };
    use semaprax::assurance_manifest::smt_discharge::{provision_from_env, RunLimits};
    let solver = provision_from_env().expect("explicit installed Z3");
    let baseline = Fixture::new("certificate-baseline", CORE, "");
    let baseline_revision = baseline.project.revision();
    let certificate = export(
        &baseline_revision,
        "accounting.total",
        &solver,
        &RunLimits::default(),
    )
    .expect("real solver creates source-bound certificate");
    assert_eq!(
        classify_drift(&certificate, &baseline_revision, "accounting.total").unwrap(),
        Drift::Exact
    );
    assert_eq!(
        replay(
            &certificate,
            &baseline_revision,
            "accounting.total",
            &solver,
            &RunLimits::default()
        )
        .unwrap()
        .caller_postcondition_scripts
        .len(),
        1
    );

    let changed_core = CORE.replace("{ value + 2 }", "{ value + 3 }");
    let changed = Fixture::new("certificate-changed", &changed_core, "");
    let changed_revision = changed.project.revision();
    assert_eq!(
        classify_drift(&certificate, &changed_revision, "accounting.total").unwrap(),
        Drift::DependencyChanged
    );

    let unrelated = Fixture::new(
        "certificate-unrelated",
        CORE,
        "@id(\"accounting.unrelated\") fn unrelated(value: i64) -> i64 { value }\n",
    );
    let unrelated_revision = unrelated.project.revision();
    assert_eq!(
        classify_drift(&certificate, &unrelated_revision, "accounting.total").unwrap(),
        Drift::UnrelatedRevision
    );
    assert!(matches!(
        replay(
            &certificate,
            &unrelated_revision,
            "accounting.total",
            &solver,
            &RunLimits::default()
        ),
        Err(ReplayFailure::Stale)
    ));
}

#[test]
fn branching_summary_profile_refuses_before_solver_invocation() {
    use semaprax::assurance_manifest::modular_law::summary::{prove_straight_line, ModularFailure};
    use semaprax::assurance_manifest::smt_discharge::RunLimits;
    let fixture = Fixture::new("branch-refusal", CORE, "");
    let path = fixture.path().join("src/app.spx");
    let source = std::fs::read_to_string(&path).unwrap();
    let changed = source.replace(
        "    tax(base(value))",
        "    if value >= 0 { tax(base(value)) } else { tax(base(value)) }",
    );
    assert_ne!(source, changed);
    let canonical = semaprax::format::canonical(&semaprax::parse(&changed, &path).unwrap());
    std::fs::write(path, canonical).unwrap();
    let revision = fixture.project.revision();
    match prove_straight_line(&revision, "accounting.total", None, &RunLimits::default()) {
        Err(ModularFailure::Refused(Refusal::BranchingSummary { .. })) => {}
        other => panic!("expected named branch refusal: {other:?}"),
    }
}

#[test]
fn lazy_summary_profile_refuses_before_solver_invocation() {
    use semaprax::assurance_manifest::modular_law::summary::{prove_straight_line, ModularFailure};
    use semaprax::assurance_manifest::smt_discharge::RunLimits;
    let extra = "@id(\"accounting.lazy\")\nfn lazy(value: i64) -> bool\n requires value >= 0\n requires value <= 100\n ensures result == true\n{ value >= 0 && base(value) >= 1 }\n";
    let fixture = Fixture::with_main(
        "lazy-refusal",
        CORE,
        extra,
        "if lazy(1) { total(1) } else { 0 }",
    );
    let revision = fixture.project.revision();
    match prove_straight_line(&revision, "accounting.lazy", None, &RunLimits::default()) {
        Err(ModularFailure::Refused(Refusal::LazySummary { .. })) => {}
        other => panic!("expected named lazy summary refusal: {other:?}"),
    }
}

#[test]
#[ignore = "requires explicitly provisioned installed Z3"]
fn installed_modular_postcondition_attaches_to_selected_strict_project() {
    use semaprax::agent_runtime::AgentCancellation;
    use semaprax::assurance_manifest::law_set::{
        strict::{RequiredLawEvidence, StrictLawPolicy},
        LawSet,
    };
    use semaprax::project::{
        install_host_strict_law_policy, with_strict_authenticated_project, ProjectExecutionOptions,
    };
    use semaprax::proof_export::{
        installed::{HostProfile, InstalledProofTool, Limits},
        installed_project::prove_modular_postcondition,
    };
    use std::collections::BTreeMap;
    let fixture = Fixture::new("selected-modular", CORE, "");
    let native = "module accounting.laws;\n@id(\"accounting.total.law\")\nlaw contract \"accounting.total\" ensures (value: i64, result: i64)\n result == value + 3\n evidence smt_proved;\n";
    let law_path = fixture.path().join("src/contracts.spx");
    let parsed = semaprax::native_law_source::parse(native, "src/contracts.spx").unwrap();
    std::fs::write(&law_path, semaprax::native_law_source::canonical(&parsed)).unwrap();
    std::fs::write(fixture.project.manifest(),
        "schema = \"semaprax.manifest.v2\"\n\n[package]\nname = \"accounting-law\"\nversion = \"1.0.0\"\n\n[modules]\nentry = \"accounting.app\"\nsources = [\"src/app.spx\", \"src/contracts.spx\", \"src/core.spx\", \"src/tests.spx\"]\nlaw_sources = [\"src/contracts.spx\"]\ntests = [\"accounting.tests\"]\n\n[exports]\nweb = [\"accounting.total\"]\n").unwrap();
    let manifest = fixture.project.manifest();
    let revision = fixture.project.revision();
    let tool_path =
        std::path::PathBuf::from(std::env::var("SEMAPRAX_LAW_Z3").expect("installed Z3 path"));
    let version = std::env::var("SEMAPRAX_LAW_Z3_VERSION").expect("installed Z3 pin");
    let tool = InstalledProofTool::open_modular_scalar(
        &tool_path,
        fixture.path(),
        &version,
        HostProfile::TrustedLocal,
        Limits::default(),
        AgentCancellation::new(),
    )
    .unwrap();
    let laws = LawSet::derive(
        &revision,
        "modular-proof-v1",
        revision.law_modules().to_vec(),
    )
    .unwrap();
    let policy = StrictLawPolicy::new(
        laws.clone(),
        BTreeMap::from([(
            "accounting.total.law".into(),
            RequiredLawEvidence::PinnedModularSmtSource {
                toolchain: version.clone(),
                accepted_translation: semaprax::assurance_manifest::modular_law::BOUNDS_V1.into(),
            },
        )]),
    )
    .unwrap();
    install_host_strict_law_policy(&manifest, &policy, vec![]).unwrap();
    let proof = prove_modular_postcondition(&revision, "src/app.spx", "accounting.total", 0, &tool)
        .expect("registered installed Z3 proves selected modular postcondition");
    with_strict_authenticated_project(&manifest, std::slice::from_ref(&proof), &[], |session| {
        session.execute_entry(&ProjectExecutionOptions::default())?;
        Ok(())
    })
    .expect("selected strict Project accepts exact modular proof");
    let error =
        with_strict_authenticated_project(&manifest, &[], &[], |_session| Ok(())).unwrap_err();
    assert_eq!(error[0].code, "SPX-LW130");
}

#[test]
#[ignore = "requires explicitly provisioned installed Z3"]
fn installed_modular_postcondition_attaches_to_selected_strict_workspace_publication() {
    use semaprax::agent_runtime::AgentCancellation;
    use semaprax::assurance_manifest::law_set::{
        protected::{
            ProtectedLawBaseline, ProtectedLawReview, SpecificationChangeApproval,
            SpecificationChangeAuthority,
        },
        strict::{RequiredLawEvidence, StrictLawPolicy},
        LawSet,
    };
    use semaprax::project::{
        apply_strict_law_publication, install_host_strict_law_policy,
        prepare_strict_law_publication, ProjectCandidate, SemanticChange, StrictCandidateLawInputs,
    };
    use semaprax::proof_export::{
        installed::{HostProfile, InstalledProofTool, Limits},
        installed_project::prove_modular_postcondition,
    };
    use std::collections::BTreeMap;

    struct Host;
    impl SpecificationChangeAuthority for Host {
        fn approve_specification_change(&mut self, _: &ProtectedLawReview) -> bool {
            true
        }
    }
    let fixture = Fixture::new("selected-modular-workspace", CORE, "");
    let native = "module accounting.laws;\n@id(\"accounting.total.law\")\nlaw contract \"accounting.total\" ensures (value: i64, result: i64)\n result == value + 3\n evidence smt_proved;\n";
    let law_path = fixture.path().join("src/contracts.spx");
    let parsed = semaprax::native_law_source::parse(native, "src/contracts.spx").unwrap();
    std::fs::write(&law_path, semaprax::native_law_source::canonical(&parsed)).unwrap();
    std::fs::write(fixture.project.manifest(),
        "schema = \"semaprax.manifest.v2\"\n\n[package]\nname = \"accounting-law\"\nversion = \"1.0.0\"\n\n[modules]\nentry = \"accounting.app\"\nsources = [\"src/app.spx\", \"src/contracts.spx\", \"src/core.spx\", \"src/tests.spx\"]\nlaw_sources = [\"src/contracts.spx\"]\ntests = [\"accounting.tests\"]\n\n[exports]\nweb = [\"accounting.total\"]\n").unwrap();
    let paths = fixture.path().join("paths.json");
    std::fs::write(&paths, concat!(r#"{"schema":"semaprax.workspace-semantic-path-set.v1","files":[{"path":"src/app.spx"},{"path":"src/contracts.spx"},{"path":"src/core.spx"},{"path":"src/tests.spx"}]}"#, "\n")).unwrap();
    let workspace = semaprax::semantic_workspace::initialize(fixture.path(), &paths).unwrap();
    let manifest = fixture.project.manifest();
    let base = fixture.project.revision();
    let tool_path =
        std::path::PathBuf::from(std::env::var("SEMAPRAX_LAW_Z3").expect("installed Z3 path"));
    let version = std::env::var("SEMAPRAX_LAW_Z3_VERSION").expect("installed Z3 pin");
    let tool = InstalledProofTool::open_modular_scalar(
        &tool_path,
        fixture.path(),
        &version,
        HostProfile::TrustedLocal,
        Limits::default(),
        AgentCancellation::new(),
    )
    .unwrap();
    let baseline = LawSet::derive(&base, "modular-proof-v1", base.law_modules().to_vec()).unwrap();
    let policy = StrictLawPolicy::new(
        baseline.clone(),
        BTreeMap::from([(
            "accounting.total.law".into(),
            RequiredLawEvidence::PinnedModularSmtSource {
                toolchain: version,
                accepted_translation: semaprax::assurance_manifest::modular_law::BOUNDS_V1.into(),
            },
        )]),
    )
    .unwrap();
    let protection = ProtectedLawBaseline::new(&base, baseline, vec![]).unwrap();
    install_host_strict_law_policy(&manifest, &policy, vec![]).unwrap();
    let old_proof =
        prove_modular_postcondition(&base, "src/app.spx", "accounting.total", 0, &tool).unwrap();

    let start = ProjectCandidate::open(base.clone(), base.project_revision()).unwrap();
    let change = SemanticChange::new(
        base.project_revision(),
        &serde_json::json!({
            "kind":"change_function_signature", "target":"accounting.base",
            "append_parameters":[{"name":"unused","type":"i64","argument":{"kind":"i64","value":0}}]
        }),
    )
    .unwrap();
    let candidate = start.apply(start.candidate_digest(), &change).unwrap();
    let laws = LawSet::derive(
        candidate.revision(),
        "modular-proof-v1",
        candidate.revision().law_modules().to_vec(),
    )
    .unwrap();
    let proof = prove_modular_postcondition(
        candidate.revision(),
        "src/app.spx",
        "accounting.total",
        0,
        &tool,
    )
    .unwrap();
    let intent = candidate.protected_law_review(&protection, &laws).unwrap();
    let approval = SpecificationChangeApproval::request(&intent, &mut Host).unwrap();
    let stale_proofs = [old_proof];
    let stale = StrictCandidateLawInputs {
        protection: &protection,
        policy: &policy,
        laws: &laws,
        proofs: &stale_proofs,
        native_proofs: &[],
        specification_approval: Some(&approval),
    };
    let proofs = [proof];
    let inputs = StrictCandidateLawInputs {
        protection: &protection,
        policy: &policy,
        laws: &laws,
        proofs: &proofs,
        native_proofs: &[],
        specification_approval: Some(&approval),
    };
    let active = fixture.path().join(".semaprax-workspace/ACTIVE");
    let before = std::fs::read(&active).unwrap();
    assert!(prepare_strict_law_publication(
        &candidate,
        &stale,
        candidate.candidate_digest(),
        fixture.path(),
        &manifest,
        &workspace,
    )
    .is_err());
    assert_eq!(std::fs::read(&active).unwrap(), before);
    let proposal = prepare_strict_law_publication(
        &candidate,
        &inputs,
        candidate.candidate_digest(),
        fixture.path(),
        &manifest,
        &workspace,
    )
    .unwrap();
    assert_eq!(std::fs::read(&active).unwrap(), before);
    let missing = StrictCandidateLawInputs {
        protection: &protection,
        policy: &policy,
        laws: &laws,
        proofs: &[],
        native_proofs: &[],
        specification_approval: Some(&approval),
    };
    assert!(prepare_strict_law_publication(
        &candidate,
        &missing,
        candidate.candidate_digest(),
        fixture.path(),
        &manifest,
        &workspace,
    )
    .is_err());
    assert_eq!(std::fs::read(&active).unwrap(), before);
    apply_strict_law_publication(
        &candidate,
        &inputs,
        candidate.candidate_digest(),
        fixture.path(),
        &manifest,
        &workspace,
        proposal.to_json().as_bytes(),
    )
    .unwrap();
    assert_ne!(std::fs::read(&active).unwrap(), before);
}

#[test]
#[cfg(unix)]
#[ignore = "requires explicitly provisioned installed Z3 and private Unix cache root"]
fn installed_modular_cache_reuses_logical_work_and_rebinds_current_project() {
    use semaprax::agent_runtime::AgentCancellation;
    use semaprax::assurance_manifest::modular_law::cache::ProofTaskCache;
    use semaprax::assurance_manifest::project::{
        derive_with_verified_proofs, ProjectAssuranceOptions,
    };
    use semaprax::proof_export::{
        installed::{HostProfile, InstalledProofTool, Limits},
        installed_project::prove_modular_postcondition_cached,
    };
    use semaprax::semantic_cache_store::{initialize, load_modular_proofs, persist_modular_proofs};
    use std::os::unix::fs::PermissionsExt;

    let extra = "@id(\"accounting.twice\")\nfn twice(value: i64) -> i64\n requires value >= 0\n requires value <= 100\n ensures result == value + value + 2\n{ value + value + 2 }\n@id(\"accounting.repeat\")\nfn repeat(value: i64) -> i64\n requires value >= 0\n requires value <= 100\n ensures result == value + value + 2\n{ twice(value) }\n";
    let fixture = Fixture::with_repeat("cache", CORE, extra);
    let revision = fixture.project.revision();
    let path =
        std::path::PathBuf::from(std::env::var("SEMAPRAX_LAW_Z3").expect("installed Z3 path"));
    let version = std::env::var("SEMAPRAX_LAW_Z3_VERSION").expect("installed Z3 version");
    let cancellation = AgentCancellation::new();
    let tool = InstalledProofTool::open_modular_scalar(
        &path,
        fixture.path(),
        &version,
        HostProfile::TrustedLocal,
        Limits::default(),
        cancellation.clone(),
    )
    .unwrap();
    let mut cache = ProofTaskCache::for_project(fixture.path()).unwrap();
    let prove = |revision: &semaprax::project::ProjectRevision,
                 target: &str,
                 cache: &mut ProofTaskCache| {
        prove_modular_postcondition_cached(
            fixture.path(),
            revision,
            "src/app.spx",
            target,
            0,
            &tool,
            cache,
        )
        .unwrap()
    };
    let (total, cold_total) = prove(&revision, "accounting.total", &mut cache);
    let (repeat, cold_repeat) = prove(&revision, "accounting.repeat", &mut cache);
    assert!(cold_total.fresh > 0 && cold_repeat.fresh > 0);
    let cold_report = derive_with_verified_proofs(
        &revision,
        &ProjectAssuranceOptions::default(),
        &[total.clone(), repeat.clone()],
    )
    .unwrap();

    let root = fixture.path().join("proof-cache");
    std::fs::create_dir(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
    initialize(&root).unwrap();
    let receipt = persist_modular_proofs(&root, &cache).unwrap();
    let mut restored = load_modular_proofs(&root, receipt.entry_digest()).unwrap();
    let (warm_total, warm_total_work) = prove(&revision, "accounting.total", &mut restored);
    let (warm_repeat, warm_repeat_work) = prove(&revision, "accounting.repeat", &mut restored);
    assert_eq!(warm_total_work.fresh + warm_repeat_work.fresh, 0);
    assert!(warm_total_work.reused > 0 && warm_repeat_work.reused > 0);
    let warm_report = derive_with_verified_proofs(
        &revision,
        &ProjectAssuranceOptions::default(),
        &[warm_total, warm_repeat],
    )
    .unwrap();
    assert_eq!(cold_report, warm_report, "only work metrics may differ");

    let core_path = fixture.path().join("src/core.spx");
    let original = std::fs::read_to_string(&core_path).unwrap();
    std::fs::write(
        &core_path,
        format!("// cache-only source comment\n{original}"),
    )
    .unwrap();
    let formatted = fixture.project.revision();
    assert_ne!(formatted.project_revision(), revision.project_revision());
    let (rebound, format_work) = prove(&formatted, "accounting.total", &mut restored);
    assert_eq!(
        format_work.fresh, 0,
        "trusted translation establishes the same logical tasks"
    );
    assert!(format_work.reused > 0);
    let rebound_report =
        derive_with_verified_proofs(&formatted, &ProjectAssuranceOptions::default(), &[rebound])
            .unwrap();
    assert!(rebound_report.contains(formatted.project_revision()));
    assert_ne!(
        rebound_report, cold_report,
        "current source evidence is newly bound"
    );
    assert!(
        derive_with_verified_proofs(
            &formatted,
            &ProjectAssuranceOptions::default(),
            std::slice::from_ref(&total),
        )
        .is_err(),
        "old source-bound proof must not be retargeted"
    );

    let changed = original.replace("\n{\n    value + 2\n}\n", "\n{\n    value + 2 + 0\n}\n");
    assert_ne!(changed, original);
    std::fs::write(&core_path, changed).unwrap();
    let leaf = fixture.project.revision();
    let (_, affected) = prove(&leaf, "accounting.total", &mut restored);
    let (_, independent) = prove(&leaf, "accounting.repeat", &mut restored);
    assert!(affected.fresh > 0 && affected.stale > 0);
    assert_eq!(independent.fresh, 0, "independent law retains logical work");
    assert!(independent.reused > 0);

    fixture.rewrite_app(|source| {
        let revised = source.replace("ensures result == value + 3", "ensures result >= value + 3");
        assert_ne!(revised, source);
        revised
    });
    let law_revision = fixture.project.revision();
    let (_, changed_law) = prove(&law_revision, "accounting.total", &mut restored);
    assert!(changed_law.fresh > 0 && changed_law.stale > 0);
    let (_, unchanged_law) = prove(&law_revision, "accounting.repeat", &mut restored);
    assert_eq!(unchanged_law.fresh, 0);

    let precondition_source = std::fs::read_to_string(&core_path).unwrap();
    let tightened = precondition_source.replacen("requires value >= 0", "requires value >= 1", 1);
    assert_ne!(tightened, precondition_source);
    std::fs::write(&core_path, tightened).unwrap();
    let precondition_revision = fixture.project.revision();
    assert!(
        prove_modular_postcondition_cached(
            fixture.path(),
            &precondition_revision,
            "src/app.spx",
            "accounting.total",
            0,
            &tool,
            &mut restored,
        )
        .is_err(),
        "tightened imported precondition invalidates the caller proof"
    );
    let (_, independent_after_precondition) =
        prove(&precondition_revision, "accounting.repeat", &mut restored);
    assert_eq!(independent_after_precondition.fresh, 0);

    let tight_tool = InstalledProofTool::open_modular_scalar(
        &path,
        fixture.path(),
        &version,
        HostProfile::TrustedLocal,
        Limits {
            version_timeout_ms: 1_000,
            proof_timeout_ms: 1,
            stream_max: 32_752,
        },
        AgentCancellation::new(),
    )
    .unwrap();
    let mut timed_cache = ProofTaskCache::for_project(fixture.path()).unwrap();
    let timed_root = fixture.path().join("timeout-cache");
    std::fs::create_dir(&timed_root).unwrap();
    std::fs::set_permissions(&timed_root, std::fs::Permissions::from_mode(0o700)).unwrap();
    initialize(&timed_root).unwrap();
    let before_timeout = persist_modular_proofs(&timed_root, &timed_cache).unwrap();
    assert!(
        prove_modular_postcondition_cached(
            fixture.path(),
            &precondition_revision,
            "src/app.spx",
            "accounting.repeat",
            0,
            &tight_tool,
            &mut timed_cache,
        )
        .is_err(),
        "one-millisecond installed process budget cannot promote a partial proof"
    );
    assert_eq!(
        persist_modular_proofs(&timed_root, &timed_cache).unwrap_err()[0].code,
        "SPX-G308",
        "timeout left the exact empty snapshot unchanged"
    );
    assert!(load_modular_proofs(&timed_root, before_timeout.entry_digest()).is_ok());

    let other = Fixture::new("cache-cross-project", CORE, extra);
    let other_revision = other.project.revision();
    assert!(prove_modular_postcondition_cached(
        other.path(),
        &other_revision,
        "src/app.spx",
        "accounting.total",
        0,
        &tool,
        &mut restored,
    )
    .is_err());

    let hex = receipt.entry_digest().strip_prefix("sha256:").unwrap();
    let envelope = root.join(format!("{hex}.bin"));
    let mut bytes = std::fs::read(&envelope).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&envelope, bytes).unwrap();
    assert!(load_modular_proofs(&root, receipt.entry_digest()).is_err());

    let cancel_root = fixture.path().join("cancel-cache");
    std::fs::create_dir(&cancel_root).unwrap();
    std::fs::set_permissions(&cancel_root, std::fs::Permissions::from_mode(0o700)).unwrap();
    initialize(&cancel_root).unwrap();
    let before_cancel = persist_modular_proofs(&cancel_root, &restored).unwrap();
    cancellation.cancel();
    assert!(
        prove_modular_postcondition_cached(
            fixture.path(),
            &precondition_revision,
            "src/app.spx",
            "accounting.repeat",
            0,
            &tool,
            &mut restored,
        )
        .is_err(),
        "cancelled tool cannot promote even a warm entry"
    );
    let after_cancel = persist_modular_proofs(&cancel_root, &restored).unwrap_err();
    assert_eq!(
        after_cancel[0].code, "SPX-G308",
        "the exact pre-cancel entry already exists, so cancellation added no task"
    );
    assert!(load_modular_proofs(&cancel_root, before_cancel.entry_digest()).is_ok());
}

#[test]
#[ignore = "requires explicitly provisioned installed Z3"]
fn real_z3_guarded_summary_checks_only_reached_calls_and_replays() {
    use semaprax::assurance_manifest::modular_law::certificate::{export_guarded, replay_guarded};
    use semaprax::assurance_manifest::smt_discharge::{provision_from_env, RunLimits};
    let solver = provision_from_env().unwrap();
    let limits = RunLimits::default();
    for (n, (body, valid)) in [
        ("value < 0 || base(value) > value", true),
        ("if value >= 0 { base(value) > value } else { true }", true),
        (
            "if value >= 0 { base(value) > value } else { base(0) == 1 }",
            true,
        ),
        ("value < 0 || (value <= 100 && base(value) > value)", true),
        ("value >= 0 || base(value) > value", false),
        ("!(value >= 0) || base(value) > value", true),
        ("if value < 0 { true } else { base(value) > value }", true),
        (
            "if value >= 0 { base(value) > value } else { false }",
            false,
        ),
        (
            "if value + 9223372036854775807 > 0 { base(0) == 1 } else { true }",
            false,
        ),
        (
            "value < 0 || (value < 1 || (value < 2 || base(value) > value))",
            false,
        ),
        ("value >= 0 && base(value) > value", false),
        ("if value < 0 { true } else { base(value) == value }", false),
        (
            "value < 0 || base(value + 9223372036854775807) > value",
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let extra = format!("@id(\"accounting.guarded\")\nfn guarded(value: i64) -> bool\n requires value <= 100\n ensures result == true\n{{ {body} }}\n");
        let fixture = Fixture::with_main(
            &format!("guarded-{n}"),
            CORE,
            &extra,
            "if guarded(1) { total(1) } else { 0 }",
        );
        let revision = fixture.project.revision();
        let exported = export_guarded(&revision, "accounting.guarded", &solver, &limits);
        assert_eq!(exported.is_ok(), valid, "{body}: {exported:?}");
        if let Ok(doc) = exported {
            let proof =
                replay_guarded(&doc, &revision, "accounting.guarded", &solver, &limits).unwrap();
            assert!(proof.caller_precondition_scripts.len() >= 3);
            let tampered = doc.replacen("accounting.guarded", "accounting.changed", 1);
            assert!(
                replay_guarded(&tampered, &revision, "accounting.guarded", &solver, &limits)
                    .is_err()
            );
        }
    }
}

#[test]
#[cfg(unix)]
#[ignore = "requires explicitly provisioned installed Z3"]
fn opaque_caller_requires_fresh_callee_and_matches_cold_replay() {
    use semaprax::agent_runtime::AgentCancellation;
    use semaprax::assurance_manifest::modular_law::cache::{
        prove_with_opaque_callees_cached, ProofTaskCache,
    };
    use semaprax::proof_export::installed::{HostProfile, InstalledProofTool, Limits};
    let fixture = Fixture::with_repeat("opaque-cache", CORE, REPEATED_CALLS);
    let path = std::path::PathBuf::from(std::env::var("SEMAPRAX_LAW_Z3").unwrap());
    let version = std::env::var("SEMAPRAX_LAW_Z3_VERSION").unwrap();
    let prove = |cache: &mut ProofTaskCache| {
        let tool = InstalledProofTool::open_modular_scalar(
            &path,
            fixture.path(),
            &version,
            HostProfile::TrustedLocal,
            Limits::default(),
            AgentCancellation::new(),
        )
        .unwrap();
        prove_with_opaque_callees_cached(
            fixture.path(),
            &fixture.project.revision(),
            "accounting.repeat",
            &tool,
            cache,
        )
    };
    let mut cache = ProofTaskCache::for_project(fixture.path()).unwrap();
    let baseline = prove(&mut cache).unwrap();
    let change = |body: &str| {
        fixture
            .project
            .write_source("src/core.spx", &CORE.replace("{ value + 1 }", body))
    };
    change("{ 1 + value }");
    let warm = prove(&mut cache).unwrap();
    let cold = prove(&mut ProofTaskCache::for_project(fixture.path()).unwrap()).unwrap();
    assert_eq!(warm.work.fresh, 1, "only the callee needs new proof work");
    assert!(warm.work.reused > 0 && cold.work.fresh > warm.work.fresh);
    assert_ne!(
        baseline.proof.plan.project_revision,
        warm.proof.plan.project_revision
    );
    assert_eq!(warm.proof.plan, cold.proof.plan);
    assert_eq!(
        warm.proof.caller_postcondition_scripts,
        cold.proof.caller_postcondition_scripts
    );
    change("{ value + 2 }");
    assert!(
        prove(&mut cache).is_err(),
        "an unchanged interface cannot mask a wrong body"
    );
    fixture.project.write_source(
        "src/core.spx",
        &CORE.replace("requires value >= 0", "requires value >= 1"),
    );
    assert!(
        prove(&mut cache).is_err(),
        "a stronger precondition must be rechecked"
    );
    change("{ 1 + value }");
    assert_eq!(prove(&mut cache).unwrap().work.fresh, 0);
}

#[test]
#[cfg(unix)]
#[ignore = "100 callers, explicit local Z3, measures elapsed time without timing assertions"]
fn one_hundred_opaque_callers_recheck_the_leaf_before_reuse() {
    use semaprax::agent_runtime::AgentCancellation;
    use semaprax::assurance_manifest::modular_law::cache::{
        prove_with_opaque_callees_cached, ProofTaskCache,
    };
    use semaprax::proof_export::installed::{HostProfile, InstalledProofTool, Limits};
    use std::fmt::Write;
    let mut extra = String::new();
    let mut entry = String::new();
    for n in 0..100 {
        writeln!(extra, "@id(\"accounting.client{n}\") fn client{n}(x: i64) -> i64 requires x >= 0 requires x <= 100 ensures result == x + 1 {{ base(x) }}").unwrap();
        writeln!(entry, "let observed{n} = client{n}(1);").unwrap();
    }
    entry.push_str("total(1)");
    let fixture = Fixture::with_main("opaque-fanout", CORE, &extra, &entry);
    let path = std::path::PathBuf::from(std::env::var("SEMAPRAX_LAW_Z3").unwrap());
    let version = std::env::var("SEMAPRAX_LAW_Z3_VERSION").unwrap();
    // Every caller is a separate proof request with the standard host budget.
    let open_tool = || {
        InstalledProofTool::open_modular_scalar(
            &path,
            fixture.path(),
            &version,
            HostProfile::TrustedLocal,
            Limits::default(),
            AgentCancellation::new(),
        )
        .unwrap()
    };
    let run = |cache: &mut ProofTaskCache, label: &str| {
        let start = std::time::Instant::now();
        let revision = fixture.project.revision();
        let mut fresh = 0;
        let mut reused = 0;
        let mut queries = 0;
        let mut plans = Vec::new();
        for n in 0..100 {
            let tool = open_tool();
            let proof = prove_with_opaque_callees_cached(
                fixture.path(),
                &revision,
                &format!("accounting.client{n}"),
                &tool,
                cache,
            )
            .unwrap();
            queries += tool.work_snapshot().reserved_solver_queries;
            fresh += proof.work.fresh;
            reused += proof.work.reused;
            plans.push(proof.proof.plan);
        }
        eprintln!(
            "fanout={label} fresh={fresh} reused={reused} reserved_queries={queries} elapsed_ms={}",
            start.elapsed().as_millis()
        );
        (plans, fresh, queries)
    };
    let mut cache = ProofTaskCache::for_project(fixture.path()).unwrap();
    let (before, _, _) = run(&mut cache, "initial");
    fixture.project.write_source(
        "src/core.spx",
        &CORE.replace("{ value + 1 }", "{ 1 + value }"),
    );
    let (warm, changed, warm_queries) = run(&mut cache, "equivalent");
    let (cold, isolated, cold_queries) = run(
        &mut ProofTaskCache::for_project(fixture.path()).unwrap(),
        "cold",
    );
    assert_ne!(before[0].project_revision, warm[0].project_revision);
    assert_eq!(cold, warm);
    assert_eq!(changed, 1);
    assert!(isolated >= 100);
    assert!(warm_queries > 0 && warm_queries < cold_queries);
    fixture
        .project
        .write_source("src/core.spx", &CORE.replace("{ value + 1 }", "{ value }"));
    let revision = fixture.project.revision();
    use semaprax::assurance_manifest::modular_law::summary::ModularFailure;
    // The installed tool only accepts the complete expected proof transcript.
    // It reports the same refusal for SAT and inconclusive solver output.
    let refusal = "installed proof tool refused: solver returned false, unknown, malformed or partial evidence";
    let mut cold_cache = ProofTaskCache::for_project(fixture.path()).unwrap();
    for n in 0..100 {
        for candidate in [&mut cache, &mut cold_cache] {
            let failure = prove_with_opaque_callees_cached(
                fixture.path(),
                &revision,
                &format!("accounting.client{n}"),
                &open_tool(),
                candidate,
            )
            .err();
            assert!(
                matches!(&failure, Some(ModularFailure::CalleeProof(reason)) if reason == refusal),
                "client{n}: {failure:?}"
            );
        }
    }
}

#[cfg(unix)]
#[path = "modular_law/opaque_edits.rs"]
mod opaque_edits;

#[test]
#[cfg(unix)]
#[ignore = "focused guarded path and query inventory, explicit Z3"]
fn guarded_inventory_and_cache_replay() {
    use semaprax::agent_runtime::AgentCancellation;
    use semaprax::assurance_manifest::modular_law::{
        cache::{prove_guarded_cached, ProofTaskCache},
        certificate::{export_guarded, replay_guarded},
        inline::inline_subject,
    };
    use semaprax::assurance_manifest::smt_discharge as smt;
    use semaprax::proof_export::installed::{HostProfile, InstalledProofTool, Limits};
    let solver = smt::provision_from_env().unwrap();
    let limits = smt::RunLimits::default();
    let id = "accounting.paths";
    for n in [1, 2, 4] {
        let terms = vec!["(if value >= 0 { base(value) } else { base(0) })"; n].join(" + ");
        let extra=format!("@id(\"{id}\") fn paths(value: i64) -> i64 requires value <= 100 ensures result >= 1 {{ {terms} }}\n");
        let f = Fixture::with_main("guard-inventory", CORE, &extra, "paths(0) + total(1)");
        let rev = f.project.revision();
        let doc = export_guarded(&rev, id, &solver, &limits).unwrap();
        let value: serde_json::Value = serde_json::from_str(&doc).unwrap();
        let inventory = &value["payload"]["guarded"];
        let paths = inventory["paths"].as_array().unwrap();
        assert_eq!(paths.len(), 2 * n);
        assert_ne!(paths[0]["path_id"], paths[1]["path_id"]);
        assert_ne!(paths[0]["guards"], paths[1]["guards"]);
        let changed = doc.replacen("accounting.paths/call/0", "accounting.paths/call/1", 1);
        assert_ne!(doc, changed);
        assert!(replay_guarded(&changed, &rev, id, &solver, &limits).is_err());
        let inline = inline_subject(&rev, id).unwrap();
        let encoding = smt::translate_function(&inline).unwrap();
        let bytes = smt::render_postcondition_script(&encoding, 0, 5000).len();
        assert!(matches!(
            smt::discharge_postcondition(&inline, 0, Some(&solver), &limits),
            smt::DischargeOutcome::Proved { .. }
        ));
        eprintln!(
            "fanout={n} guarded_bytes={} guarded_queries={} inline_bytes={bytes} inline_queries=1",
            inventory["query_bytes"], inventory["queries"]
        );
        if n != 1 {
            continue;
        }
        let mut cache = ProofTaskCache::for_project(f.path()).unwrap();
        let verify = |cache: &mut ProofTaskCache| {
            let tool = InstalledProofTool::open_modular_scalar(
                &solver.binary,
                f.path(),
                &std::env::var("SEMAPRAX_LAW_Z3_VERSION").unwrap(),
                HostProfile::TrustedLocal,
                Limits::default(),
                AgentCancellation::new(),
            )
            .unwrap();
            prove_guarded_cached(f.path(), &f.project.revision(), id, &tool, cache)
        };
        assert!(verify(&mut cache).unwrap().work.fresh > 0);
        assert_eq!(verify(&mut cache).unwrap().work.fresh, 0);
        f.project
            .write_source("src/core.spx", &CORE.replace("{ value + 1 }", "{ value }"));
        assert!(verify(&mut cache).is_err());
        assert!(replay_guarded(&doc, &f.project.revision(), id, &solver, &limits).is_err());
    }
}

#[test]
#[ignore = "guarded read-only failure path, requires provisioned Z3"]
fn guarded_inventory_explains_first_call_without_satisfying_the_law() {
    use semaprax::assurance_manifest::{
        law_set::{
            self as l,
            strict::{self, RequiredLawEvidence, StrictLawPolicy},
            workflow::StrictSnapshot,
        },
        smt_discharge as smt,
    };
    let solver = smt::provision_from_env().unwrap();
    let extra="@id(\"accounting.unreached\") fn unreached(value: i64) -> bool requires value <= 100 ensures result == true { value >= 1 || base(value) > value }\n";
    let f = Fixture::with_main(
        "first-reached",
        &CORE.replace("requires value >= 0", "requires value >= 1"),
        extra,
        "if unreached(1) { total(1) } else { 0 }",
    );
    let rev = f.project.revision();
    let law = "accounting.reached";
    let group = l::LawModule {
        module_id: "accounting.laws".into(),
        source_path: "src/app.spx".into(),
        assumptions: vec![],
        laws: vec![l::LawDefinition {
            law_id: law.into(),
            selector: l::LawSelector::Contract {
                declaration_id: "accounting.unreached".into(),
                clause: l::ContractKind::Postcondition,
                proposition: "result == true".into(),
            },
            assumption_ids: vec![],
            requires_laws: vec![],
            evidence: l::EvidenceRequirement::SmtProved,
        }],
    };
    let laws = l::LawSet::derive(&rev, "checked-v1", vec![group]).unwrap();
    let policy = StrictLawPolicy::new(
        laws.clone(),
        std::collections::BTreeMap::from([(law.into(), RequiredLawEvidence::SmtSource)]),
    )
    .unwrap();
    let report = strict::derive(&rev, &laws, &policy, &[]).unwrap();
    let state = StrictSnapshot::capture(&report, &rev, &laws, &policy, &[], &[]).unwrap();
    let view = state
        .guarded_call_detail(
            &rev,
            &laws,
            state.id(),
            law,
            &solver,
            &smt::RunLimits::default(),
            8192,
        )
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&view).unwrap();
    assert_eq!(value["accepted"], false);
    assert_eq!(value["goal"]["guards"][0], "value <= 100");
    let failure = &value["first_function_failure"];
    assert_eq!(failure["stage"], "call", "{value}");
    assert_eq!(failure["path"]["path_id"], "accounting.unreached/call/0");
    assert_eq!(failure["path"]["guards"][0][1], false);
    assert_eq!(failure["disposition"], "abstract_counterexample");
    assert_eq!(value["witness_values"], "redacted");
}
