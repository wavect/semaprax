//! The verdict over one source file without a manifest: the clauses that
//! `check <file>` accepts, the file's own tests, samples of its functions and
//! laws. There is no lock to verify.

use std::collections::BTreeSet;

use super::{
    clauses_of, render, sample_source, sampled_laws, Clause, ProjectContractVerdict,
    ProjectDecidedClauses, Tests,
};
use crate::ast::Program;
use crate::declared_inputs::{self, CommandSteps};
use crate::hir::ResolvedProgram;
use crate::interpreter::{observation, ContractFailureDetail, FailureDetail};

/// Judge the contracts of one checked source. `program` and `resolved` come
/// from `source`, and `decided` holds what its bodies and clauses decide.
pub fn source_contract_verdict(
    path: &str,
    source: &str,
    program: &Program,
    resolved: &ResolvedProgram,
    decided: &ProjectDecidedClauses,
) -> ProjectContractVerdict {
    let mut clauses = Vec::new();
    clauses_of(path, source, program, decided, &mut clauses);
    let tests = run_declared(program, resolved, &mut clauses);
    let sampled = sample_source(source, path, &mut clauses);
    sampled_laws(crate::properties::sample_laws(program, &[]), &mut clauses);
    render(&clauses, &tests, sampled, None, ("source_path", path))
}

/// Run the `test_` functions of the file. They speak for a clause only when
/// all of them passed. `main` is not run, since it may act on the host.
fn run_declared(program: &Program, resolved: &ResolvedProgram, clauses: &mut [Clause]) -> Tests {
    let mut tests = Tests {
        status: "none",
        named_cases: 0,
        skipped_cases: 0,
        diagnostic: None,
    };
    let declared = match declared_inputs::tests(program, false) {
        Ok(declared) => declared,
        Err(errors) => {
            tests.status = "skipped";
            tests.diagnostic = errors.first().map(|error| error.code);
            return tests;
        }
    };
    let steps = CommandSteps::named(None);
    let mut called = BTreeSet::new();
    let mut passed = true;
    for test in &declared {
        let (run, observed) =
            observation::observe(false, || declared_inputs::interpret(resolved, test, steps));
        let run = match run {
            Ok(run) => run,
            Err(errors) => {
                tests.status = "skipped";
                tests.diagnostic = errors.first().map(|error| error.code);
                return tests;
            }
        };
        tests.named_cases += 1;
        passed &= test.failure(&run).is_none();
        if let Some(failure) = run.detail.as_ref().and_then(FailureDetail::contract) {
            violated(clauses, failure);
        }
        called.extend(observed.functions.into_keys());
    }
    if declared.is_empty() {
        return tests;
    }
    tests.status = if passed { "passed" } else { "failed" };
    if passed {
        for clause in clauses.iter_mut() {
            if called.contains(&clause.owner) {
                clause.evaluated.push("held in passing tests".to_owned());
            }
        }
    }
    tests
}

fn violated(clauses: &mut [Clause], failure: &ContractFailureDetail) {
    let arguments = failure
        .arguments
        .iter()
        .map(|argument| format!("{} = {}", argument.name, argument.value))
        .collect::<Vec<_>>()
        .join(", ");
    // A record invariant fails as a `requires` of its constructor, so the
    // clause is found by its place.
    for clause in clauses
        .iter_mut()
        .filter(|clause| clause.at == failure.clause_span.start)
    {
        clause.violated = Some(format!("violated in the tests with {arguments}"));
    }
}
