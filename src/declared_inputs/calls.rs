//! Expectations about the host calls a test made, in their order.
//!
//! A call is the operation's name, and for a file operation the path after one
//! space: `file_read in/a.txt`. An expectation names an operation, which then
//! matches each of its calls, or one such call.

use super::{ARGUMENTS, CLOCK, ENVIRONMENT, FILE_READ, FILE_WRITE, STDERR, STDIN, STDOUT};
use crate::ast::{TestInput, TestInputKind};
use crate::filesystem_provider::validate_path;
use crate::interpreter::effect_trace::{EffectCall, EffectOperand};

/// The most calls one failure message lists.
const MAX_LISTED: usize = 16;

/// The operations an expectation can name, with the effect each one uses.
/// `stdout_append` and `println` are `stdout_write` calls, as in a recording.
static OPERATIONS: [(&str, &str); 13] = [
    ("args_len", ARGUMENTS),
    ("arg_utf8", ARGUMENTS),
    ("stdin_read", STDIN),
    ("env_len", ENVIRONMENT),
    ("env_name_utf8", ENVIRONMENT),
    ("env_value_utf8", ENVIRONMENT),
    ("file_read", FILE_READ),
    ("file_read_text", FILE_READ),
    ("file_write_new", FILE_WRITE),
    ("file_write_atomic", FILE_WRITE),
    ("stdout_write", STDOUT),
    ("stderr_write", STDERR),
    ("clock_read", CLOCK),
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum CallRule {
    Called(String),
    NotCalled(String),
    FollowedBy(String, String),
    Count(String, usize),
}

/// Only the first word has selector syntax. A path can itself contain
/// '=' or an answer spelling and must be compared byte for byte.
struct Selector<'a> {
    operation: &'a str,
    path: Option<&'a str>,
    answer: Option<&'a str>,
}

impl<'a> Selector<'a> {
    fn parse(call: &'a str) -> Self {
        let (head, path) = call
            .split_once(' ')
            .map_or((call, None), |(op, p)| (op, Some(p)));
        let (operation, answer) = head
            .split_once('=')
            .map_or((head, None), |(op, a)| (op, Some(a)));
        Self {
            operation,
            path,
            answer,
        }
    }

    fn covers(&self, call: &Self) -> bool {
        self.operation == call.operation && (self.path.is_none() || self.path == call.path)
    }

    fn matches(&self, call: &Self) -> bool {
        self.covers(call) && (self.answer.is_none() || self.answer == call.answer)
    }
}

/// Decorate only the reads whose answers the test explicitly requested.
/// The underlying trace, comparison and witness paths retain the operation
/// and operands. No result bytes are copied into a diagnostic or report.
pub(super) fn describe(call: &EffectCall, empty: Option<bool>, rules: &[CallRule]) -> String {
    let mut name = made(call);
    if let Some(empty) = empty {
        let actual = Selector::parse(&name);
        let requested = |rule: &str| {
            let rule = Selector::parse(rule);
            rule.answer.is_some() && rule.covers(&actual)
        };
        if rules.iter().any(|rule| match rule {
            CallRule::Called(s) | CallRule::NotCalled(s) | CallRule::Count(s, _) => requested(s),
            CallRule::FollowedBy(a, b) => requested(a) || requested(b),
        }) {
            name.insert_str(
                call.operation.len(),
                if empty { "=empty" } else { "=nonempty" },
            );
        }
    }
    name
}

/// The effect that `call` uses, or why it is no call.
pub(super) fn effect(call: &str) -> Result<&'static str, String> {
    let Selector {
        operation: name,
        path,
        answer,
    } = Selector::parse(call);
    if let Some(answer) = answer {
        if !matches!(name, "stdin_read" | "file_read" | "file_read_text")
            || !matches!(answer, "empty" | "nonempty")
        {
            return Err(format!(
                "invalid answer selector `{call}`. Use `=empty` or `=nonempty` on `stdin_read`, `file_read` or `file_read_text`"
            ));
        }
    }
    let Some((_, effect)) = OPERATIONS.iter().find(|(known, _)| *known == name) else {
        let known: Vec<&str> = OPERATIONS.iter().map(|(name, _)| *name).collect();
        return Err(format!(
            "`{name}` is not a host call; write one of {}",
            known.join(", ")
        ));
    };
    match path {
        Some(_) if ![FILE_READ, FILE_WRITE].contains(effect) => Err(format!(
            "only a file operation takes a path after its name; write `{name}`"
        )),
        Some(path) if validate_path(path.as_bytes()).is_err() => Err(format!(
            "`{path}` is not a relative path of names separated by `/`"
        )),
        _ => Ok(*effect),
    }
}

/// A call the test made, in the form an expectation names it.
pub(super) fn made(call: &EffectCall) -> String {
    match call.operands.first() {
        Some(EffectOperand::Bytes(path)) if call.operation.starts_with("file_") => {
            format!("{} {}", call.operation, String::from_utf8_lossy(path))
        }
        _ => call.operation.to_owned(),
    }
}

/// The calls an attribute names.
pub(super) fn named(item: &TestInput) -> &[String] {
    match item.kind {
        TestInputKind::ExpectCalled
        | TestInputKind::ExpectNotCalled
        | TestInputKind::ExpectFollowedBy => &item.values,
        TestInputKind::ExpectCallCount => &item.values[..1],
        _ => &[],
    }
}

impl CallRule {
    /// The rule of an attribute whose calls [`effect`] accepted.
    pub(super) fn of(item: &TestInput) -> Result<Self, String> {
        let first = item.values[0].clone();
        Ok(match item.kind {
            TestInputKind::ExpectCalled => Self::Called(first),
            TestInputKind::ExpectNotCalled => Self::NotCalled(first),
            TestInputKind::ExpectFollowedBy => Self::FollowedBy(first, item.values[1].clone()),
            _ => {
                let text = &item.values[1];
                let count = text.parse::<usize>().ok();
                Self::Count(
                    first,
                    count
                        .filter(|count| count.to_string() == *text)
                        .ok_or_else(|| {
                            format!("`{text}` is not a count; write digits, as in \"2\"")
                        })?,
                )
            }
        })
    }

    /// Why `calls` break this rule; `None` when they keep it.
    pub(super) fn failure(&self, calls: &[String]) -> Option<String> {
        let positions = |rule: &str| -> Vec<usize> {
            let selector = Selector::parse(rule);
            let matching = calls
                .iter()
                .enumerate()
                .filter(|(_, call)| selector.matches(&Selector::parse(call)));
            matching.map(|(index, _)| index).collect()
        };
        let broken = match self {
            Self::Called(call) => positions(call)
                .is_empty()
                .then(|| format!("`{call}` was not called")),
            Self::NotCalled(call) => positions(call)
                .first()
                .map(|index| format!("`{call}` was called, as call {}", index + 1)),
            Self::FollowedBy(first, second) => match positions(first).last() {
                None => {
                    // A read with the other answer needs no fallback. Still
                    // require the read itself, including any requested path.
                    let selector = Selector::parse(first);
                    let other = selector.answer.is_some()
                        && calls.iter().any(|call| {
                            let call = Selector::parse(call);
                            call.answer.is_some() && selector.covers(&call)
                        });
                    (!other).then(|| format!("`{first}` was not called"))
                }
                Some(last) => (!positions(second).iter().any(|index| index > last))
                    .then(|| format!("`{first}` was not followed by `{second}`")),
            },
            Self::Count(call, expected) => {
                let actual = positions(call).len();
                (actual != *expected)
                    .then(|| format!("`{call}` was called {actual} times, expected {expected}"))
            }
        }?;
        Some(format!("{broken}; {}", listed(calls)))
    }
}

/// The calls as one bounded line.
fn listed(calls: &[String]) -> String {
    if calls.is_empty() {
        return "the test made no host call".to_owned();
    }
    let shown: Vec<String> = calls
        .iter()
        .take(MAX_LISTED)
        .map(|call| super::shortened(&call.escape_debug().to_string()))
        .collect();
    let more = match calls.len() - shown.len() {
        0 => String::new(),
        more => format!(", and {more} more"),
    };
    format!("the calls were {}{more}", shown.join(", "))
}
