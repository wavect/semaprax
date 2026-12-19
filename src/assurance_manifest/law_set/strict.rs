//! Complete law coverage joined only to independently derived Project evidence.
//! No proof URL, method record, report, or artifact hash creates evidence here.
use super::{evaluate, invalid, wire, LawPolicy, LawSelector, LawSet, ModelKind, Result};
use crate::assurance_manifest::{model_checking as mc, VerifiedProjectProof};
use crate::diagnostic::Diagnostic;
use crate::project::ProjectRevision;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const SCHEMA: &str = "semaprax.strict-law-assurance.v1";

/// Method requirements form separate profiles, not a total evidence ordering.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub enum RequiredLawEvidence {
    CompilerStatic,
    /// Accept the entire pinned export trust profile explicitly. Narrower
    /// assumption policies fail closed rather than guessing which are unused.
    PinnedLeanSource {
        toolchain: String,
        accepted_assumptions: Vec<String>,
        accepted_axioms: Vec<String>,
    },
    ReferenceModel {
        model_digest: String,
        minimum_states: usize,
        minimum_depth: usize,
        minimum_transitions: usize,
    },
    /// Distinct from a reference model: the entire finite table is executed
    /// from checked Project source and the public caller route is inspected.
    SourceProtocolSafety {
        evidence_digest: String,
        minimum_states: usize,
        minimum_depth: usize,
        minimum_transitions: usize,
    },
    /// Conditional foreign policy is consumed only with builder-owned
    /// publication evidence. This core route deliberately remains open.
    ForeignConditionalGuard {
        adapter_digest: String,
        summary_digest: String,
        accepted_conditions: Vec<String>,
    },
    /// Unpinned legacy request: use the explicit pinned SMT trust profile.
    SmtSource,
    /// Exact installed Z3 version and the frozen checked-arithmetic source
    /// translation profile must both be independently accepted by the host.
    PinnedSmtSource {
        toolchain: String,
        accepted_translation: String,
    },
    /// Exact installed Z3 version plus explicit LAW-06 straight-line summary
    /// translation acceptance. A no-call SMT policy cannot cover this proof.
    PinnedModularSmtSource {
        toolchain: String,
        accepted_translation: String,
    },
    /// Exact LAW-07 aggregate scalarization and installed Z3 proof. No scalar
    /// or modular profile may satisfy this distinct translation policy.
    PinnedStructuredSmtSource {
        toolchain: String,
        accepted_translation: String,
    },
    /// Exact LAW-07 aggregate scalarization and pinned Lean proof. The host
    /// accepts the semantic kernel pin and every explicit export assumption.
    PinnedStructuredLeanSource {
        toolchain: String,
        accepted_translation: String,
        accepted_assumptions: Vec<String>,
        accepted_axioms: Vec<String>,
    },
    /// LAW-08 source-bound list induction, bound to the separately held
    /// authored proof module digest and the real pinned Lean kernel.
    PinnedListInductionLean {
        toolchain: String,
        proof_module_sha256: String,
        accepted_axioms: Vec<String>,
    },
    /// Artifact association is not a proof that lowering preserves semantics.
    VerifiedLowering,
}

/// Retained by the host independently of candidate manifests. Every protected
/// law requires exactly one requirement; a missing/added law cannot disappear.
#[derive(Clone, Debug)]
pub struct StrictLawPolicy {
    baseline: LawSet,
    inventory: LawPolicy,
    requirements: BTreeMap<String, RequiredLawEvidence>,
    digest: String,
}
impl StrictLawPolicy {
    pub fn new(
        baseline: LawSet,
        requirements: BTreeMap<String, RequiredLawEvidence>,
    ) -> Result<Self> {
        if requirements.len() > super::MAX_LAWS {
            return Err(super::capacity());
        }
        if requirements.len() != baseline.payload.laws.len()
            || baseline
                .payload
                .laws
                .iter()
                .any(|law| !requirements.contains_key(&law.definition.law_id))
        {
            return Err(invalid(
                "strict requirements must cover the exact independently selected law inventory",
            ));
        }
        let inventory = LawPolicy::strict(baseline.clone())?;
        let digest = wire::digest(
            b"semaprax.strict-law-policy.v1\0",
            &wire::canonical(&json!({"baseline":baseline.digest(),"requirements":requirements}))?,
        );
        Ok(Self {
            baseline,
            inventory,
            requirements,
            digest,
        })
    }
    pub fn baseline(&self) -> &LawSet {
        &self.baseline
    }
    pub fn requirements(&self) -> &BTreeMap<String, RequiredLawEvidence> {
        &self.requirements
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn base_revision(&self) -> &str {
        &self.baseline.payload.project_revision
    }
}

/// Read-only necessary evidence; no source, process, publication or build authority.
/// Opaque proofs are supplied by the already explicit trusted kernel boundary;
/// this API never resolves a proof_ref or silently starts an external tool.
pub fn derive(
    revision: &ProjectRevision,
    laws: &LawSet,
    policy: &StrictLawPolicy,
    proofs: &[VerifiedProjectProof],
) -> Result<String> {
    derive_with_native_proofs(revision, laws, policy, proofs, &[])
}

/// Join host-held checked native scalar propositions before settling inventory
/// assumptions and prerequisite laws. Evidence remains bound to this revision.
pub fn derive_with_native_proofs(
    revision: &ProjectRevision,
    laws: &LawSet,
    policy: &StrictLawPolicy,
    proofs: &[VerifiedProjectProof],
    native_proofs: &[super::native_proof::VerifiedLawProof],
) -> Result<String> {
    derive_with_inventory(revision, laws, policy, proofs, native_proofs).map(|(report, _)| report)
}

pub(super) fn derive_with_inventory(
    revision: &ProjectRevision,
    laws: &LawSet,
    policy: &StrictLawPolicy,
    proofs: &[VerifiedProjectProof],
    native_proofs: &[super::native_proof::VerifiedLawProof],
) -> Result<(String, Value)> {
    if proofs.len() > super::MAX_LAWS {
        return Err(super::capacity());
    }
    let inventory = evaluate::derive_report_with_evidence(
        revision,
        laws,
        &policy.inventory,
        proofs,
        native_proofs,
    )?;
    let inventory_value = wire::report_value(&inventory)?;
    let mut rows = Vec::new();
    let law_rows = inventory_value["laws"]
        .as_array()
        .ok_or_else(|| invalid("derived law inventory is missing"))?;
    for row in law_rows {
        let id = row["law_id"]
            .as_str()
            .ok_or_else(|| invalid("derived law identity is missing"))?;
        let reason = match policy.requirements.get(id) {
            None => Some("law_requirement_missing"),
            Some(_) if row["status"] != "present" => Some("law_missing_unsupported_or_open"),
            Some(requirement) => check_requirement(laws, id, row, requirement),
        };
        rows.push(json!({"law_id":id,"obligation_id":row["obligation_id"],"semantic_digest":row["semantic_digest"],"satisfied":reason.is_none(),"failure":reason,"requirement":policy.requirements.get(id),"evidence":row["evidence"]}));
    }
    let satisfied = rows.iter().filter(|row| row["satisfied"] == true).count();
    let report = wire::canonical(&json!({
        "schema":SCHEMA,"project_revision":revision.project_revision(),"program_root":laws.payload.program_root,
        "policy_digest":policy.digest,"baseline_law_digest":policy.baseline.digest(),"law_digest":laws.digest(),
        "inventory_report_digest":wire::digest(b"semaprax.strict-law-inventory.v1\0",&inventory),
        "accepted":!rows.is_empty() && satisfied == rows.len(),"counts":{"required":rows.len(),"satisfied":satisfied},
        "laws":rows,"source_authority":false,"execution_authority":false,"publication_authority":false,
        "nonclaims":["source_proof_is_not_proved_lowering","no_external_tool_invoked","opaque_kernel_evidence_requires_a_trusted_host_capability"]
    }))?;
    Ok((report, inventory_value))
}

/// Exact rederivation rejects altered/partial rows, forged success, stale source,
/// dependency, policy or proof identities. Submitted report bytes are never input
/// to evidence selection or to Project assurance derivation.
pub fn require(
    document: &str,
    revision: &ProjectRevision,
    laws: &LawSet,
    policy: &StrictLawPolicy,
    proofs: &[VerifiedProjectProof],
) -> Result<()> {
    require_with_native_proofs(document, revision, laws, policy, proofs, &[])
}

/// Exact replay requires the same independently held opaque proof bundles.
pub fn require_with_native_proofs(
    document: &str,
    revision: &ProjectRevision,
    laws: &LawSet,
    policy: &StrictLawPolicy,
    proofs: &[VerifiedProjectProof],
    native_proofs: &[super::native_proof::VerifiedLawProof],
) -> Result<()> {
    if document.len() > super::MAX_BYTES {
        return Err(super::capacity());
    }
    let expected = derive_with_native_proofs(revision, laws, policy, proofs, native_proofs)?;
    if document != expected {
        return Err(super::drift(
            "strict law report differs from independent exact Project, law, policy or proof replay",
        ));
    }
    let report: Value = serde_json::from_str(&expected)
        .map_err(|_| invalid("invalid derived strict law report"))?;
    if report["accepted"] != true {
        return Err(vec![Diagnostic::io("SPX-LW130", "strict law coverage is missing, unsupported, inconclusive or fails its method/trust requirements")]);
    }
    Ok(())
}

fn check_requirement(
    laws: &LawSet,
    id: &str,
    row: &Value,
    requirement: &RequiredLawEvidence,
) -> Option<&'static str> {
    let Some(law) = laws
        .payload
        .laws
        .iter()
        .find(|law| law.definition.law_id == id)
    else {
        return Some("law_definition_missing");
    };
    let evidence = &row["evidence"];
    match requirement {
        RequiredLawEvidence::CompilerStatic => {
            let held_architecture = matches!(
                law.definition.selector,
                LawSelector::ForbidReaches { .. } | LawSelector::ProtocolRealizersBound { .. }
            ) && evidence["claims"][0]["status"] == "held";
            let compiler = evidence["methods"].as_array().is_some_and(|methods| {
                methods
                    .iter()
                    .any(|method| method["class"] == "compiler_proved")
            });
            (!held_architecture && !compiler).then_some("compiler_static_evidence_missing")
        }
        RequiredLawEvidence::PinnedLeanSource {
            toolchain,
            accepted_assumptions,
            accepted_axioms,
        } => {
            if toolchain != crate::proof_export::PINNED_TOOLCHAIN {
                return Some("kernel_toolchain_not_accepted");
            }
            if crate::proof_export::ASSUMPTIONS
                .iter()
                .any(|(id, _)| !accepted_assumptions.iter().any(|accepted| accepted == id))
                || crate::proof_export::kernel_report::STANDARD_AXIOMS
                    .iter()
                    .any(|id| !accepted_axioms.iter().any(|accepted| accepted == id))
            {
                return Some("kernel_translation_assumptions_or_axioms_not_accepted");
            }
            let confirmed = evidence["methods"].as_array().is_some_and(|methods| {
                methods.iter().any(|method| {
                    method["class"] == "theorem_proved"
                        && method["tool"] == crate::proof_export::KERNEL_IDENTITY
                        && method["tool_version"] == *toolchain
                        && method["bounds"].as_str().is_some_and(|bounds| {
                            bounds.starts_with(crate::proof_export::PROFILE_V1)
                        })
                })
            });
            (!confirmed).then_some("kernel_confirmed_exact_project_evidence_missing")
        }
        RequiredLawEvidence::ReferenceModel {
            model_digest,
            minimum_states,
            minimum_depth,
            minimum_transitions,
        } => {
            let LawSelector::ModelProperty { model, .. } = &law.definition.selector else {
                return Some("model_scope_does_not_match_law");
            };
            let (descriptor, bounds) = match model {
                ModelKind::Authorization => (
                    &mc::authorization_model::DESCRIPTOR,
                    mc::authorization_model::BOUNDS,
                ),
                ModelKind::Handle => (&mc::handle_model::DESCRIPTOR, mc::handle_model::BOUNDS),
            };
            if mc::model_digest(descriptor, bounds) != *model_digest
                || evidence["model_digest"] != *model_digest
            {
                return Some("reference_model_domain_or_identity_mismatch");
            }
            if bounds.max_states < *minimum_states
                || bounds.max_depth < *minimum_depth
                || bounds.max_transitions < *minimum_transitions
            {
                return Some("reference_model_bound_insufficient");
            }
            (evidence["verified"] != true || evidence["scope"] != "reference_model_only")
                .then_some("reference_model_not_verified")
        }
        RequiredLawEvidence::SourceProtocolSafety {
            evidence_digest,
            minimum_states,
            minimum_depth,
            minimum_transitions,
        } => {
            let LawSelector::SourceProtocolSafety { bounds, .. } = &law.definition.selector else {
                return Some("source_protocol_scope_does_not_match_law");
            };
            if bounds.max_states < *minimum_states
                || bounds.max_depth < *minimum_depth
                || bounds.max_transitions < *minimum_transitions
            {
                return Some("source_protocol_bound_insufficient");
            }
            if evidence["schema"] != mc::source_protocol::SOURCE_PROTOCOL_SCHEMA
                || evidence["status"] != "model_checked"
                || evidence["trace_replay"] != "not_applicable"
                || evidence["evidence_digest"] != *evidence_digest
            {
                return Some("source_protocol_source_or_domain_identity_mismatch");
            }
            None
        }
        RequiredLawEvidence::ForeignConditionalGuard { .. } => {
            Some("builder_owned_foreign_publication_evidence_required")
        }
        RequiredLawEvidence::SmtSource => Some("solver_confirmed_project_attachment_unavailable"),
        RequiredLawEvidence::PinnedSmtSource {
            toolchain,
            accepted_translation,
        } => {
            if accepted_translation != crate::assurance_manifest::smt_discharge::BOUNDS_V1 {
                return Some("smt_translation_profile_not_accepted");
            }
            let confirmed = evidence["methods"].as_array().is_some_and(|methods| {
                methods.iter().any(|method| {
                    method["class"] == "smt_proved"
                        && method["tool"] == "z3"
                        && method["tool_version"] == *toolchain
                        && method["bounds"] == *accepted_translation
                })
            });
            (!confirmed).then_some("solver_confirmed_exact_project_evidence_missing")
        }
        RequiredLawEvidence::PinnedModularSmtSource {
            toolchain,
            accepted_translation,
        } => {
            if accepted_translation != crate::assurance_manifest::modular_law::BOUNDS_V1 {
                return Some("modular_smt_translation_profile_not_accepted");
            }
            let confirmed = evidence["methods"].as_array().is_some_and(|methods| {
                methods.iter().any(|method| {
                    method["class"] == "smt_proved"
                        && method["tool"] == "z3"
                        && method["tool_version"] == *toolchain
                        && method["bounds"] == *accepted_translation
                })
            });
            (!confirmed).then_some("modular_solver_confirmed_exact_project_evidence_missing")
        }
        RequiredLawEvidence::PinnedStructuredSmtSource {
            toolchain,
            accepted_translation,
        } => {
            if accepted_translation
                != crate::assurance_manifest::structured_law::installed::SMT_PROFILE
            {
                return Some("structured_smt_translation_profile_not_accepted");
            }
            let confirmed = evidence["methods"].as_array().is_some_and(|methods| {
                methods.iter().any(|method| {
                    method["class"] == "smt_proved"
                        && method["tool"] == "z3"
                        && method["tool_version"] == *toolchain
                        && method["bounds"] == *accepted_translation
                })
            });
            (!confirmed).then_some("structured_solver_confirmed_exact_project_evidence_missing")
        }
        RequiredLawEvidence::PinnedStructuredLeanSource {
            toolchain,
            accepted_translation,
            accepted_assumptions,
            accepted_axioms,
        } => {
            if toolchain != crate::proof_export::PINNED_TOOLCHAIN
                || accepted_translation
                    != crate::assurance_manifest::structured_law::installed::LEAN_PROFILE
            {
                return Some("structured_kernel_or_translation_profile_not_accepted");
            }
            if crate::proof_export::ASSUMPTIONS
                .iter()
                .any(|(id, _)| !accepted_assumptions.iter().any(|accepted| accepted == id))
                || crate::proof_export::kernel_report::STANDARD_AXIOMS
                    .iter()
                    .any(|id| !accepted_axioms.iter().any(|accepted| accepted == id))
            {
                return Some("structured_kernel_assumptions_or_axioms_not_accepted");
            }
            let confirmed = evidence["methods"].as_array().is_some_and(|methods| {
                methods.iter().any(|method| {
                    method["class"] == "theorem_proved"
                        && method["tool"] == crate::proof_export::KERNEL_IDENTITY
                        && method["tool_version"] == *toolchain
                        && method["bounds"] == *accepted_translation
                })
            });
            (!confirmed).then_some("structured_kernel_confirmed_exact_project_evidence_missing")
        }
        RequiredLawEvidence::PinnedListInductionLean {
            toolchain,
            proof_module_sha256,
            accepted_axioms,
        } => {
            if !matches!(law.definition.selector, LawSelector::ListInduction { .. })
                || toolchain != crate::proof_export::PINNED_TOOLCHAIN
                || evidence["proof_module_sha256"] != *proof_module_sha256
            {
                return Some("list_induction_source_module_or_kernel_profile_not_accepted");
            }
            let Some(axioms) = evidence["axioms"].as_array() else {
                return Some("list_induction_axiom_inventory_missing");
            };
            if axioms.iter().any(|row| {
                row.as_array().is_none_or(|pair| {
                    pair.len() != 2
                        || pair[1].as_array().is_none_or(|names| {
                            names.iter().any(|name| {
                                name.as_str().is_none_or(|name| {
                                    !accepted_axioms.iter().any(|accepted| accepted == name)
                                })
                            })
                        })
                })
            }) {
                return Some("list_induction_axioms_not_accepted");
            }
            let confirmed = evidence["methods"].as_array().is_some_and(|methods| {
                methods.iter().any(|method| {
                    method["class"] == "theorem_proved"
                        && method["tool"] == crate::proof_export::KERNEL_IDENTITY
                        && method["tool_version"] == *toolchain
                        && (method["bounds"] == crate::proof_export::list_induction::PROFILE
                            || method["bounds"]
                                == crate::proof_export::list_induction::IMMUTABLE_PROFILE)
                })
            });
            (!confirmed).then_some("list_induction_installed_kernel_evidence_missing")
        }
        RequiredLawEvidence::VerifiedLowering => Some("proved_lowering_evidence_unavailable"),
    }
}
