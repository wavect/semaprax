//! Tests of a Project that declare their inputs
//! (`docs/PROJECT-TEST-CASES-V1.md`, "Declared inputs").

use crate::declared_inputs::{self, DeclaredTest};
use crate::diagnostic::Diagnostic;
use crate::interpreter::FailureDetail;
use crate::properties::{sample_laws, LawSample};

use super::execution::cases;
use super::{ProjectContractFailure, ProjectProfile, ProjectRevision, ProjectRuntimeFault};

impl ProjectRevision {
    /// The `main` and the cases of the test module when one of them declares
    /// inputs, else `None`. Once one does, all of them run on declared inputs.
    pub fn declared_tests(&self) -> Result<Option<Vec<DeclaredTest>>, Vec<Diagnostic>> {
        match self.declaring_test_module()? {
            Some(program) => self.admit_declared_tests(&program).map(Some),
            None => Ok(None),
        }
    }

    /// The `main` and the cases of the test module, for an engine that only has
    /// declared answers. A test without attributes declares that it reads
    /// nothing, and one that needs an input is refused.
    pub fn tests_on_declared_answers(&self) -> Result<Vec<DeclaredTest>, Vec<Diagnostic>> {
        for source in &self.sources {
            let program =
                crate::parse(source.source(), source.path()).map_err(|error| vec![error])?;
            if program.module == self.manifest.test_module() {
                return self.admit_declared_tests(&program);
            }
        }
        Err(vec![Diagnostic::io(
            "SPX-F105",
            format!(
                "the Project has no test module `{}`",
                self.manifest.test_module()
            ),
        )])
    }

    fn admit_declared_tests(
        &self,
        program: &crate::ast::Program,
    ) -> Result<Vec<DeclaredTest>, Vec<Diagnostic>> {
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
        declared_inputs::tests(program, true)
    }

    /// Sample the laws of every source outside `dependencies/`, in source order
    /// (`docs/FILE-LAWS-V1.md`). A law may call an imported function when the
    /// test or entry program of the Project profile retains the law.
    pub fn sample_laws(&self) -> Result<Vec<LawSample>, Vec<Diagnostic>> {
        let linked = [&self.test_program, &self.entry_program];
        let mut samples = Vec::new();
        for source in &self.sources {
            // Only a source that spells a law is parsed again.
            if source.path().starts_with("dependencies/")
                || source.source_graph_schema() == "semaprax.native-law.v1"
                || !source.source().contains("law ")
            {
                continue;
            }
            let program =
                crate::parse(source.source(), source.path()).map_err(|error| vec![error])?;
            samples.extend(sample_laws(&program, &linked));
        }
        Ok(samples)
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
