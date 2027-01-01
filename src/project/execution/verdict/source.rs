//! The verdict over one source file without a manifest: the clauses that
//! `check <file>` accepts, the file's own tests, samples of its functions and
//! laws. There is no lock to verify.

use std::collections::BTreeSet;

use super::{
    clauses_of, judge_samples, render, reproduce, sample_source, sampled_laws, Clause,
    ProjectContractVerdict, ProjectDecidedClauses, Tests,
};
use crate::ast::Program;
use crate::declared_inputs::{self, CommandSteps, TestOutcome};
use crate::hir::ResolvedProgram;
use crate::interpreter::{observation, ContractFailureDetail, FailureDetail};

/// The steps that the sample behind a warning may take in one source.
const WARNING_SAMPLE_STEPS: usize = 250_000;

/// The `ensures` clauses of one checked source that a property sample breaks,
/// by the byte where the clause starts, with what the verdict says of it. Each
/// is a call that was run, so it needs no verdict to be believed. Sampling is
/// hermetic. It is for a warning, so it takes at most 250,000 steps, and no
/// more than `budget` holds, which loses them. A joined program's spans point
/// into the concatenated sources, which cannot be reparsed as one module.
pub fn sampled_counterexamples(
    path: &str,
    source: &str,
    joined: Option<&Program>,
    budget: &mut usize,
) -> Vec<(usize, String)> {
    let parsed;
    let program = match joined {
        Some(program) => program,
        None => {
            let Ok(single) = crate::parse(source, path) else {
                return Vec::new();
            };
            parsed = single;
            &parsed
        }
    };
    let mut clauses = Vec::new();
    let decided = ProjectDecidedClauses::new();
    clauses_of(path, source, program, &decided, &mut clauses);
    if clauses.iter().all(|clause| clause.phase != "ensures") {
        return Vec::new();
    }
    let allowed = (*budget).min(WARNING_SAMPLE_STEPS);
    let mut left = allowed;
    // A carrier caller must be appended to one parseable module. Use the
    // canonical checked program for a join and original text for a single file.
    let standalone = joined.is_none().then_some(source);
    let report = crate::properties::sample_within(program, standalone, &mut left);
    *budget -= allowed - left;
    judge_samples(report.ok(), path, &mut clauses);
    clauses
        .into_iter()
        .filter_map(|clause| Some((clause.at, clause.violated?)))
        .collect()
}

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
    let verdict = render(&clauses, &tests, sampled, None, ("source_path", path));
    super::sites::add(verdict, decided, &[(path, source)])
}

/// Let a `main` without effects speak for the clauses it reaches. It is not a
/// test: its result is not judged and only a contract failure counts against
/// anything. A `main` with effects is not run.
fn observe_main(
    program: &Program,
    resolved: &ResolvedProgram,
    steps: CommandSteps,
    clauses: &mut [Clause],
) {
    let pure = program.functions.iter().any(|function| {
        function.name == "main" && function.effects.is_empty() && function.yields.is_none()
    });
    if !pure {
        return;
    }
    let Ok(declared) = declared_inputs::tests(program, true) else {
        return;
    };
    for main in declared.iter().filter(|test| test.name() == "main") {
        let (run, observed) =
            observation::observe(false, || declared_inputs::interpret(resolved, main, steps));
        let Ok(run) = run else {
            return;
        };
        if let Some(failure) = run.detail.as_ref().and_then(FailureDetail::contract) {
            violated(clauses, failure, "when main ran");
        }
        if matches!(run.outcome, TestOutcome::Returned(_)) {
            for clause in clauses.iter_mut() {
                if observed.functions.contains_key(&clause.owner) {
                    clause.evaluated.push("held when main ran".to_owned());
                }
            }
        }
    }
}

/// Run the `test_` functions of the file, which speak for a clause only when
/// all of them passed, and then `main`.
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
    observe_main(program, resolved, steps, clauses);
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
            violated(clauses, failure, "in the tests");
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

fn violated(clauses: &mut [Clause], failure: &ContractFailureDetail, when: &str) {
    let is_clause = |clause: &Clause| clause.at == failure.clause_span.start;
    if super::invariants::violated(clauses, &failure.function_id, when, is_clause) {
        return;
    }
    let arguments = failure
        .arguments
        .iter()
        .map(|argument| format!("{} = {}", argument.name, argument.value))
        .collect::<Vec<_>>()
        .join(", ");
    let values: Vec<_> = failure.arguments.iter().map(|a| a.value.as_str()).collect();
    // A record invariant fails as a `requires` of its constructor, so the
    // clause is found by its place.
    for clause in clauses
        .iter_mut()
        .filter(|clause| clause.at == failure.clause_span.start)
    {
        let call = reproduce(clause.call.as_deref(), &values);
        clause.violated = Some(format!("violated {when} with {arguments}{call}"));
    }
}
