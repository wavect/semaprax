//! The tests of a Project that runs as one program: the `main` of its test
//! module, and the cases and laws of every module. They run as those of a
//! single file do (`docs/PROJECT-PROGRAM-V1.md`).

use std::collections::BTreeSet;

use super::ProjectProgram;
use crate::ast::Function;
use crate::declared_inputs::{self, CaseBudget, DeclaredTest};
use crate::diagnostic::Diagnostic;
use crate::properties::{sample_selected_laws, LawSample};

impl ProjectProgram {
    /// The `main` of the test module, then the cases of all modules, to run in
    /// [`Self::whole`]. Each has only the inputs that it declares.
    pub fn tests(&self) -> Result<Vec<DeclaredTest>, Vec<Diagnostic>> {
        let main = self
            .own_functions()
            .filter(|function| self.test_main.as_ref() == Some(&function.stable_id));
        self.runs(main.chain(self.case_functions()))
    }

    /// Sample the laws of all modules, as `semaprax test` does for a file.
    pub fn sample_laws(&self) -> Vec<LawSample> {
        self.sample_laws_of(&|_| true)
    }

    /// Whether [`Self::sample_laws`] has a law to sample.
    pub fn declares_laws(&self) -> bool {
        self.law_functions().next().is_some()
    }

    pub(in crate::project) fn test_module(&self) -> &str {
        &self.test_module
    }

    pub(in crate::project) fn test_main(&self) -> Option<&str> {
        self.test_main.as_deref()
    }

    /// The functions of the Project's own modules.
    pub(in crate::project) fn own_functions(&self) -> impl Iterator<Item = &Function> + '_ {
        self.joined.functions[..self.own].iter()
    }

    pub(in crate::project) fn case_functions(&self) -> impl Iterator<Item = &Function> + '_ {
        self.own_functions()
            .filter(|function| declared_inputs::is_case(function))
    }

    pub(in crate::project) fn law_functions(&self) -> impl Iterator<Item = &Function> + '_ {
        self.own_functions().filter(|function| function.is_law())
    }

    /// The runs of `functions` on the inputs that they declare.
    pub(in crate::project) fn runs<'a>(
        &self,
        functions: impl Iterator<Item = &'a Function>,
    ) -> Result<Vec<DeclaredTest>, Vec<Diagnostic>> {
        let tests = declared_inputs::tests_of(
            functions,
            &self.joined.path,
            declared_inputs::TestClock::Project,
        )
        .map_err(|errors| self.locate(errors))?;
        Ok(tests
            .into_iter()
            .map(|test| {
                let name = self.authored(test.name());
                test.named(name)
            })
            .collect())
    }

    /// Sample the laws whose stable identity is `selected`.
    pub(in crate::project) fn sample_laws_of(
        &self,
        selected: &dyn Fn(&str) -> bool,
    ) -> Vec<LawSample> {
        self.sampled(selected, None)
    }

    /// The stable identities of the laws of all modules, in sampling order.
    pub fn law_ids(&self) -> Vec<&str> {
        self.law_functions()
            .map(|law| law.stable_id.as_str())
            .collect()
    }

    /// Sample the `selected` laws, each as one case of `budget`.
    pub fn sample_laws_within(
        &self,
        selected: &dyn Fn(&str) -> bool,
        budget: &CaseBudget,
    ) -> Vec<LawSample> {
        self.sampled(selected, Some(budget))
    }

    fn sampled(
        &self,
        selected: &dyn Fn(&str) -> bool,
        budget: Option<&CaseBudget>,
    ) -> Vec<LawSample> {
        let own: BTreeSet<&str> = self.law_ids().into_iter().collect();
        let selected = |id: &str| own.contains(id) && selected(id);
        sample_selected_laws(&self.joined, &[], &[], &selected, budget)
            .into_iter()
            .map(|law| law.respelled(&|text| self.authored(text)))
            .collect()
    }
}
