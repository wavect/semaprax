//! Source, installed tool, and strict policy fixtures shared by both law harnesses.
use crate::image_project::ProjectFixture;
use semaprax::{
    agent_runtime::AgentCancellation,
    assurance_manifest::law_set::{
        strict::RequiredLawEvidence, ContractKind, EvidenceRequirement, LawDefinition, LawModule,
        LawSelector, LawSet,
    },
    proof_export::installed::{HostProfile, InstalledProofTool, Limits, ToolKind},
};
use std::path::PathBuf;

pub(crate) fn module() -> LawModule {
    LawModule {
        module_id: "calculator.laws".into(),
        source_path: "src/core.spx".into(),
        assumptions: vec![],
        laws: vec![LawDefinition {
            law_id: "calculator.divide.nonzero".into(),
            selector: LawSelector::Contract {
                declaration_id: "calculator.divide".into(),
                clause: ContractKind::Precondition,
                proposition: "right != 0".into(),
            },
            assumption_ids: vec![],
            requires_laws: vec![],
            evidence: EvidenceRequirement::RuntimeGuarded,
        }],
    }
}

pub(crate) fn fresh_project(label: &str, false_law: bool) -> ProjectFixture {
    let source = format!("module app.fresh;\n@id(\"fresh.seventeen\")\nfn seventeen(a: i64) -> i64\n requires a >= 0\n requires a <= 100\n ensures result == a + {}\n{{ a + 17 }}\n@id(\"fresh.main\")\nfn main() -> i64 {{ seventeen(0) }}\n", if false_law {18} else {17});
    let tests = "module app.tests;\n@id(\"fresh.tests\")\nfn main() -> i64 { 0 }\n";
    let manifest = "schema = \"semaprax.project.v8\"\nname = \"fresh-law\"\nversion = \"1.0.0\"\nprofile = \"owned-data-api.v1\"\nentry = \"app.fresh\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\nweb_exports = []\ntests = [\"app.tests\"]\n";
    let sources = [("src/app.spx", source.as_str()), ("src/tests.spx", tests)];
    ProjectFixture::from_sources(&format!("installed-law-{label}"), manifest, &sources)
}

pub(crate) fn provisioned(project: &ProjectFixture, kind: ToolKind) -> InstalledProofTool {
    let prefix = if kind == ToolKind::Lean {
        "SEMAPRAX_LAW_LEAN"
    } else {
        "SEMAPRAX_LAW_Z3"
    };
    let path = PathBuf::from(std::env::var(prefix).expect("explicit installed tool path required"));
    let version =
        std::env::var(format!("{prefix}_VERSION")).expect("explicit exact version pin required");
    InstalledProofTool::open(
        &path,
        project.path(),
        kind,
        &version,
        HostProfile::TrustedLocal,
        Limits::default(),
        AgentCancellation::new(),
    )
    .unwrap()
}

pub(crate) fn laws(revision: &semaprax::project::ProjectRevision, kind: ToolKind) -> LawSet {
    let mut declared = module();
    declared.source_path = "src/app.spx".into();
    declared.laws[0].law_id = "fresh.law.seventeen".into();
    declared.laws[0].selector = LawSelector::Contract {
        declaration_id: "fresh.seventeen".into(),
        clause: ContractKind::Postcondition,
        proposition: "result == a + 17".into(),
    };
    declared.laws[0].evidence = if kind == ToolKind::Lean {
        EvidenceRequirement::TheoremProved
    } else {
        EvidenceRequirement::SmtProved
    };
    LawSet::derive(revision, "checked-v1", vec![declared]).unwrap()
}
pub(crate) fn requirement(tool: &InstalledProofTool) -> RequiredLawEvidence {
    if tool.kind() == ToolKind::Z3 {
        RequiredLawEvidence::PinnedSmtSource {
            toolchain: tool.expected_version().into(),
            accepted_translation: semaprax::assurance_manifest::smt_discharge::BOUNDS_V1.into(),
        }
    } else {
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
}
