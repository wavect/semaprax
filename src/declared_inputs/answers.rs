//! Several answers for one `@given_…` input, and the runs they make.

use super::DeclaredInputs;
use crate::ast::{TestInput, TestInputKind};

/// The most combinations of answers one test runs. A test that declares more
/// is reported as incomplete and does not pass.
pub const MAX_RUNS: usize = 64;

/// The answers of one attribute, each as an attribute with that answer alone.
pub(super) fn split(item: &TestInput) -> Vec<TestInput> {
    let one = |values: Vec<String>| TestInput {
        kind: item.kind,
        values,
        span: item.span,
    };
    let (key, answers) = match item.kind {
        TestInputKind::GivenFile | TestInputKind::GivenEnv => item.values.split_at(1),
        TestInputKind::GivenStdin => item.values.split_at(0),
        _ => return vec![item.clone()],
    };
    answers
        .iter()
        .map(|answer| one([key, std::slice::from_ref(answer)].concat()))
        .collect()
}

/// Whether both attributes answer the same input.
pub(super) fn same_input(left: &TestInput, right: &TestInput) -> bool {
    left.kind == right.kind
        && match left.kind {
            TestInputKind::GivenFile | TestInputKind::GivenEnv => left.values[0] == right.values[0],
            _ => true,
        }
}

/// The answer that takes the most of the limits.
pub(super) fn largest(answers: &[TestInput]) -> &TestInput {
    let size = |item: &TestInput| {
        (
            item.values.len() > crate::command_io_ops::MAX_ARGUMENTS as usize,
            item.values.iter().map(String::len).sum::<usize>(),
        )
    };
    answers
        .iter()
        .max_by_key(|item| size(item))
        .expect("an input has an answer")
}

/// The inputs of one run, with the answers chosen for it.
pub(super) struct Run {
    pub(super) inputs: DeclaredInputs,
    /// The chosen answers as attributes; empty when no input has several.
    pub(super) given: Vec<String>,
}

/// One run for each combination, up to [`MAX_RUNS`], and how many combinations
/// there are. The answers of the last attribute change first.
pub(super) fn runs(mut inputs: DeclaredInputs) -> (Vec<Run>, usize) {
    let choices = std::mem::take(&mut inputs.choices);
    let combinations = choices
        .iter()
        .fold(1usize, |total, answers| total.saturating_mul(answers.len()));
    let runs = (0..combinations.min(MAX_RUNS))
        .map(|mut rest| {
            let mut run = Run {
                inputs: inputs.clone(),
                given: Vec::with_capacity(choices.len()),
            };
            for answers in choices.iter().rev() {
                let answer = &answers[rest % answers.len()];
                rest /= answers.len();
                run.inputs.give(answer);
                let mut text = String::new();
                crate::format::write_test_input(&mut text, answer);
                run.given.push(text);
            }
            run.given.reverse();
            run
        })
        .collect();
    (runs, combinations)
}
