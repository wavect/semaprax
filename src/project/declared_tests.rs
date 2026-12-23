//! Tests of a Project that declare their inputs
//! (`docs/PROJECT-TEST-CASES-V1.md`, "Declared inputs").

use crate::declared_inputs::{self, DeclaredTest};
use crate::diagnostic::Diagnostic;
use crate::interpreter::FailureDetail;

use super::execution::cases;
use super::{ProjectContractFailure, ProjectProfile, ProjectRevision, ProjectRuntimeFault};

impl ProjectRevision {
    /// The `main` and the cases of the test module when one of them declares
    /// inputs, else `None`. Once one does, all of them run on declared inputs.
    pub fn declared_tests(&self) -> Result<Option<Vec<DeclaredTest>>, Vec<Diagnostic>> {
        let Some(program) = self.declaring_test_module()? else {
            return Ok(None);
        };
        let profile = self.manifest.project_profile();
        if matches!(
            profile,
            ProjectProfile::SourceCommandSelectedFileV1
                | ProjectProfile::SourceCommandSelectedFileResourceV1
                | ProjectProfile::SourceCommandResourceOutputV1
        ) {
            return Err(vec![Diagnostic::io(
                "SPX-F118",
                "declared test inputs do not cover this Project profile's larger texts and selected files",
            )
            .with_help("use the source-command.v1 profile, or test the functions in a single file with `semaprax test <file.spx>`")]);
        }
        declared_inputs::tests(&program, true).map(Some)
    }

    /// The pure runners have no declared answers to give.
    pub(super) fn refuse_declared_tests(&self) -> Result<(), Vec<Diagnostic>> {
        if self.declaring_test_module()?.is_none() {
            return Ok(());
        }
        Err(vec![Diagnostic::io(
            "SPX-F118",
            "the test module declares test inputs, which this operation does not provide",
        )
        .with_help(
            "run `semaprax test`, alone or with --json, --summary, --max-steps or --target native",
        )])
    }

    fn declaring_test_module(&self) -> Result<Option<crate::ast::Program>, Vec<Diagnostic>> {
        for source in &self.sources {
            let text = source.source();
            // Only a source that spells an attribute is parsed again.
            if !text.contains("@given_") && !text.contains("@expect_") {
                continue;
            }
            let program = crate::parse(text, source.path()).map_err(|error| vec![error])?;
            if program.module == self.manifest.test_module() && declared_inputs::declares(&program)
            {
                return Ok(Some(program));
            }
        }
        Ok(None)
    }

    /// The failing clause or expression of a declared test, in these sources.
    pub fn declared_test_detail(
        &self,
        detail: &FailureDetail,
    ) -> (Option<ProjectContractFailure>, Option<ProjectRuntimeFault>) {
        (
            detail
                .contract()
                .map(|detail| cases::contract_failure(self, detail)),
            detail
                .fault()
                .map(|detail| cases::runtime_fault(self, detail)),
        )
    }
}
