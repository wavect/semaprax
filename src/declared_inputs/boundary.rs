//! Runs of the declared tests with boundary answers in place of the given ones
//! (`docs/PROJECT-TEST-CASES-V1.md`, "Boundary answers").
//!
//! Each run changes one input of a test and keeps the first answer of every
//! other one. The test's expectations belong to the given answers, so a run is
//! no pass or failure of the test: it has an [`Ending`].

use super::{evaluate, Answers, DeclaredTest, TestOutcome};
use crate::command_io_ops::{self, MAX_ARGUMENTS, MAX_INPUT_BYTES};
use crate::diagnostic::Diagnostic;
use crate::filesystem_provider::{MAX_FILE_BYTES, MAX_TOTAL_BYTES};
use crate::hir::ResolvedProgram;
use crate::interpreter::FailureDetail;

/// One input a test declares.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Input {
    File(String),
    Environment(String),
    Stdin,
    Arguments,
}

impl Input {
    pub fn text(&self) -> String {
        match self {
            Self::File(path) => format!("file {path}"),
            Self::Environment(name) => format!("environment {name}"),
            Self::Stdin => "stdin".to_owned(),
            Self::Arguments => "arguments".to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Boundary {
    /// No bytes; for the arguments, no argument.
    Empty,
    /// As much as the limits leave next to the other answers.
    Largest,
    /// No such file or variable.
    Missing,
    /// The given bytes and one that no UTF-8 text contains.
    InvalidUtf8,
}

impl Boundary {
    const ALL: [Self; 4] = [Self::Empty, Self::Largest, Self::Missing, Self::InvalidUtf8];

    pub const fn text(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Largest => "largest",
            Self::Missing => "missing",
            Self::InvalidUtf8 => "invalid_utf8",
        }
    }
}

/// How a run with a boundary answer ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ending {
    /// The test returned, with any value.
    Returned,
    /// The operation that takes the answer refused it by its status.
    Refused,
    /// The program accepted the answer and then did not finish: another
    /// status, a contract, a bound or a read of an undeclared file.
    Failed,
}

impl Ending {
    pub const fn text(self) -> &'static str {
        match self {
            Self::Returned => "returned",
            Self::Refused => "refused",
            Self::Failed => "failed",
        }
    }

    fn of(outcome: &TestOutcome, boundary: Boundary) -> Self {
        let refusal = |domain: &str, code: u32| {
            domain == crate::filesystem_ops::STATUS_DOMAIN
                || (boundary == Boundary::InvalidUtf8
                    && [
                        (
                            crate::string_ops::TEXT_STATUS_DOMAIN,
                            crate::string_ops::TEXT_INVALID_UTF8_CODE,
                        ),
                        (
                            command_io_ops::STATUS_DOMAIN,
                            command_io_ops::ARG_INVALID_UTF8,
                        ),
                        // `string_from_utf8` on the bytes of stdin or a file.
                        (
                            crate::string_ops::CONVERT_STATUS_DOMAIN,
                            crate::string_ops::CONVERT_OUT_OF_RANGE_CODE,
                        ),
                    ]
                    .contains(&(domain, code)))
        };
        match outcome {
            TestOutcome::Returned(_) => Self::Returned,
            TestOutcome::LanguageFailure { domain, code } if refusal(domain, *code) => {
                Self::Refused
            }
            _ => Self::Failed,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BoundaryRun {
    pub stable_id: String,
    pub input: Input,
    pub boundary: Boundary,
    /// The size of the answer.
    pub bytes: usize,
    pub ending: Ending,
    pub outcome: TestOutcome,
    pub detail: Option<FailureDetail>,
}

impl BoundaryRun {
    /// What the run did, as in the report of a failed test.
    pub fn text(&self) -> String {
        self.outcome.text()
    }
}

/// Run each test on the boundary answers of each input it declares, on the
/// interpreter. The declared inputs bound the number of runs.
pub fn run(
    program: &ResolvedProgram,
    tests: &[DeclaredTest],
    max_steps: usize,
) -> Result<Vec<BoundaryRun>, Vec<Diagnostic>> {
    let mut runs = Vec::new();
    // The first run of a test has the first answer of each input, and the runs
    // of one test stand together.
    for test in tests.chunk_by(|left, right| left.stable_id == right.stable_id) {
        let test = &test[0];
        let given = Answers::of(&test.inputs);
        for input in inputs(test) {
            for boundary in Boundary::ALL {
                let Some((answers, bytes)) = changed(&given, &input, boundary) else {
                    continue;
                };
                let (run, _) = evaluate(program, &test.stable_id, answers, max_steps, false)?;
                runs.push(BoundaryRun {
                    stable_id: test.stable_id.clone(),
                    input: input.clone(),
                    boundary,
                    bytes,
                    ending: Ending::of(&run.outcome, boundary),
                    outcome: run.outcome,
                    detail: run.detail,
                });
            }
        }
    }
    Ok(runs)
}

fn inputs(test: &DeclaredTest) -> Vec<Input> {
    let declared = &test.inputs;
    let mut inputs: Vec<Input> = declared.files.keys().cloned().map(Input::File).collect();
    inputs.extend(declared.stdin.iter().map(|_| Input::Stdin));
    inputs.extend(declared.arguments.iter().map(|_| Input::Arguments));
    inputs.extend(declared.environment.keys().cloned().map(Input::Environment));
    inputs
}

/// `given` with one boundary answer and its size, or `None` when a host cannot
/// give that answer.
fn changed(given: &Answers, input: &Input, boundary: Boundary) -> Option<(Answers, usize)> {
    let mut answers = given.clone();
    let shared = given.stdin.len()
        + given.arguments.iter().map(Vec::len).sum::<usize>()
        + given
            .environment
            .iter()
            .map(|(name, value)| name.len() + value.len())
            .sum::<usize>();
    // What the limits leave for an answer that now has `size` bytes.
    let room = |size: usize| MAX_INPUT_BYTES as usize - (shared - size);
    let bytes = match input {
        Input::File(path) => {
            let path = path.clone().into_bytes();
            let earlier = answers.files.remove(&path)?;
            let others: usize = answers.files.values().map(Vec::len).sum();
            let room = MAX_FILE_BYTES.min(MAX_TOTAL_BYTES - others);
            match answer(&earlier, room, boundary) {
                Some(bytes) => {
                    let size = bytes.len();
                    answers.files.insert(path, bytes);
                    size
                }
                None => {
                    answers.missing = Some(path);
                    0
                }
            }
        }
        Input::Stdin => {
            answers.stdin = answer(&given.stdin, room(given.stdin.len()), boundary)?;
            answers.stdin.len()
        }
        Input::Arguments => {
            let room = room(given.arguments.iter().map(Vec::len).sum());
            answers.arguments = arguments(&given.arguments, room, boundary)?;
            answers.arguments.iter().map(Vec::len).sum()
        }
        Input::Environment(name) => {
            let earlier = answers.environment.remove(name)?;
            // A host refuses an environment that is not UTF-8 by itself.
            if boundary == Boundary::InvalidUtf8 {
                return None;
            }
            match answer(earlier.as_bytes(), room(earlier.len()), boundary) {
                Some(bytes) => {
                    let size = bytes.len();
                    let value = String::from_utf8(bytes).ok()?;
                    answers.environment.insert(name.clone(), value);
                    size
                }
                None => 0,
            }
        }
    };
    Some((answers, bytes))
}

/// The boundary answer in place of `given`; `None` for a missing one.
fn answer(given: &[u8], room: usize, boundary: Boundary) -> Option<Vec<u8>> {
    match boundary {
        Boundary::Empty => Some(Vec::new()),
        Boundary::Largest => {
            // Whole copies of the given text, so that it stays UTF-8 and keeps
            // its lines.
            let unit = if given.is_empty() { &b"a"[..] } else { given };
            let mut bytes = unit.repeat(room / unit.len());
            bytes.resize(room, b'a');
            Some(bytes)
        }
        Boundary::Missing => None,
        Boundary::InvalidUtf8 => {
            let mut bytes = given.to_vec();
            bytes.truncate(room.saturating_sub(1));
            bytes.push(0xff);
            Some(bytes)
        }
    }
}

fn arguments(given: &[Vec<u8>], room: usize, boundary: Boundary) -> Option<Vec<Vec<u8>>> {
    match boundary {
        Boundary::Empty => Some(Vec::new()),
        Boundary::Largest => {
            let count = MAX_ARGUMENTS as usize;
            let each = room / count;
            Some(
                (0..count)
                    .map(|index| {
                        let first = given.get(index % given.len().max(1));
                        let text = first.map_or(&[][..], Vec::as_slice);
                        answer(text, each, boundary).unwrap_or_default()
                    })
                    .collect(),
            )
        }
        // `Empty` is the run without arguments.
        Boundary::Missing => None,
        Boundary::InvalidUtf8 => {
            let mut arguments = given.to_vec();
            if arguments.is_empty() {
                arguments.push(Vec::new());
            }
            let others: usize = arguments[1..].iter().map(Vec::len).sum();
            arguments[0] = answer(&arguments[0], room - others, boundary)?;
            Some(arguments)
        }
    }
}
