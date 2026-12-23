//! Name suggestions: one ranking for a misspelled function name, and the
//! signature line every suggestion carries.
//!
//! A candidate that the written name is a prefix of, or that is a prefix of
//! the written name, ranks above every candidate found by edit distance. A
//! suggestion is made only when one candidate is best. The line under the
//! suggestion is a line of a hole report (`docs/TYPED-HOLES-V1.md`), so one
//! reader serves both. `docs/TYPE-DETAIL-V1.md` owns the contract.

use crate::ast::Function;
use crate::source_verify::edit_distance;

/// Candidates longer than this are never suggested.
const MAX_NAME_BYTES: usize = 64;
/// The shorter of two names in a prefix match has at least this many bytes.
const MIN_PREFIX_BYTES: usize = 3;

/// The outcome of ranking the candidates for one written name.
pub(crate) enum Nearest {
    Unique(String),
    Tied,
    Absent,
}

/// How many bytes `name` and `candidate` differ by when one is a prefix of
/// the other, the shorter one is at least [`MIN_PREFIX_BYTES`] long and at
/// least half as long as the longer one.
fn prefix_gap(name: &str, candidate: &str) -> Option<usize> {
    let (short, long) = if name.len() <= candidate.len() {
        (name, candidate)
    } else {
        (candidate, name)
    };
    (short.len() >= MIN_PREFIX_BYTES && short.len() * 2 >= long.len() && long.starts_with(short))
        .then(|| long.len() - short.len())
}

/// The best candidate for `name`. Prefix matches rank first, by the bytes
/// they differ by; then come candidates within `1 + name.len() / 5` edits,
/// by distance. Two best candidates of one rank are a tie. A candidate equal
/// to `name` is not counted, and callers pass each candidate once.
pub(crate) fn nearest<I, S>(name: &str, candidates: I) -> Nearest
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let threshold = 1 + name.len() / 5;
    let mut best: Option<((usize, usize), String)> = None;
    let mut tied = false;
    for candidate in candidates {
        let candidate = candidate.as_ref();
        if candidate.len() > MAX_NAME_BYTES || candidate == name {
            continue;
        }
        let rank = match prefix_gap(name, candidate) {
            Some(gap) => (0, gap),
            None => {
                let distance = edit_distance(name.as_bytes(), candidate.as_bytes());
                if distance > threshold {
                    continue;
                }
                (1, distance)
            }
        };
        let held = best.as_ref().map(|(held, _)| *held);
        if held == Some(rank) {
            tied = true;
        } else if held.is_none_or(|held| rank < held) {
            best = Some((rank, candidate.to_owned()));
            tied = false;
        }
    }
    match best {
        Some(_) if tied => Nearest::Tied,
        Some((_, candidate)) => Nearest::Unique(candidate),
        None => Nearest::Absent,
    }
}

/// The line of a hole report for the function `name`: `function <signature>`
/// for a declared one, `built-in <signature>` for a compiler-owned function
/// of the curated list, and nothing for any other name.
pub(crate) fn function_line(name: &str, declared: Option<&Function>) -> Option<String> {
    match declared {
        Some(function) => Some(format!(
            "function {}",
            crate::typed_holes::signature_as(name, function)
        )),
        None => crate::typed_holes::builtin_signature(name)
            .map(|signature| format!("built-in {signature}")),
    }
}

/// `text` with `line` under it, indented as in a hole report.
pub(crate) fn with_line(mut text: String, line: Option<String>) -> String {
    if let Some(line) = line {
        text.push_str("\n    ");
        text.push_str(&line);
    }
    text
}

/// The help of an unknown function whose nearest name is `name`.
pub(crate) fn function_help(name: &str, declared: Option<&Function>) -> String {
    with_line(
        format!("did you mean `{name}`?"),
        function_line(name, declared),
    )
}
