//! Name suggestions: one ranking for a misspelled function name, and the
//! signature line every suggestion carries.
//!
//! A candidate that the written name is a prefix of, or that is a prefix of
//! the written name, ranks above every candidate found by edit distance. A
//! direct call can break a spelling tie by arity among eligible local
//! declarations. A suggestion requires one best candidate. The line under the
//! suggestion is a line of a hole report (`docs/TYPED-HOLES-V1.md`), so one
//! reader serves both. `docs/TYPE-DETAIL-V1.md` owns the contract.

use crate::ast::program_source::ProgramSource;
use crate::ast::{ExprKind, Function, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;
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
    nearest_matching(name, candidates, |_| None)
}

/// Resolve a spelling tie only when every tied candidate can be classified
/// and exactly one matches. Lower ranks never compete on this second key.
pub(crate) fn nearest_matching<I, S>(
    name: &str,
    candidates: I,
    matches: impl Fn(&str) -> Option<bool>,
) -> Nearest
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut matching = None;
    let mut certain = true;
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
        if let Some((_, first)) = best.as_ref().filter(|(old, _)| *old == rank) {
            if certain {
                // Classify the first name once, only when a tie arises.
                let previous = (!tied).then_some(first.as_str());
                for tied_name in previous.into_iter().chain([candidate]) {
                    match matches(tied_name) {
                        Some(false) => {}
                        Some(true) if matching.is_none() => matching = Some(tied_name.to_owned()),
                        _ => {
                            certain = false;
                            break;
                        }
                    }
                }
            }
            tied = true;
        } else if held.is_none_or(|held| rank < held) {
            best = Some((rank, candidate.to_owned()));
            tied = false;
            matching = None;
            certain = true;
        }
    }
    match best {
        Some(_) if tied && certain => matching.map_or(Nearest::Tied, Nearest::Unique),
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

/// A value name shorter than this is neither corrected nor suggested.
const MIN_VALUE_BYTES: usize = 3;

/// The suggestions that need the whole program and so are made after the
/// verifier, from its rows alone: the nearest binding for an unknown value,
/// and the fields of a suggested variant case. The oracle and witness copies
/// of the verifier produce the same rows, so they stay in step.
pub(crate) fn complete(program: &dyn ProgramSource, diagnostics: &mut [Diagnostic]) {
    for diagnostic in diagnostics.iter_mut() {
        let help = match diagnostic.help.as_deref() {
            None => value_help(program, diagnostic),
            Some(help) => case_line(program, help).map(|line| format!("{help}\n    {line}")),
        };
        if let Some(help) = help {
            diagnostic.help = Some(help);
        }
    }
}

/// `did you mean` for an unknown value: the one nearest name the syntax binds
/// before the read, with its type and mode when the syntax shows the type.
fn value_help(program: &dyn ProgramSource, diagnostic: &Diagnostic) -> Option<String> {
    let (name, _) = diagnostic
        .message
        .strip_prefix("unknown value `")?
        .split_once('`')?;
    if name.len() < MIN_VALUE_BYTES {
        return None;
    }
    let span = diagnostic.span?;
    let (function, target) = crate::typed_holes::locate(program, span.start, span.end)?;
    if !matches!(&target.kind, ExprKind::Var(written) if written == name) {
        return None;
    }
    let bindings = crate::typed_holes::lexical_bindings(program, function, target);
    let names = bindings
        .iter()
        .map(|(bound, _, _)| bound)
        .filter(|bound| bound.len() >= MIN_VALUE_BYTES);
    let Nearest::Unique(candidate) = nearest(name, names) else {
        return None;
    };
    let line = bindings
        .iter()
        .find(|(bound, _, _)| *bound == candidate)
        .and_then(|(_, ty, mode)| {
            ty.as_ref()
                .map(|ty| format!("binding {candidate}: {ty} ({mode})"))
        });
    Some(with_line(format!("did you mean `{candidate}`?"), line))
}

/// The line under ``did you mean `Type::Case { ... }`?``: the case with the
/// fields it declares.
fn case_line(program: &dyn ProgramSource, help: &str) -> Option<String> {
    let (owner, case) = help
        .strip_prefix("did you mean `")?
        .strip_suffix(" { ... }`?")?
        .split_once("::")?;
    let declaration = program
        .types()
        .iter()
        .find(|declaration| declaration.name == owner)?;
    let TypeDeclarationKind::Variant { cases } = &declaration.kind else {
        return None;
    };
    let case = cases.iter().find(|declared| declared.name == case)?;
    if case.fields.is_empty() {
        return Some(format!("case {owner}::{} {{}}", case.name));
    }
    let fields = case
        .fields
        .iter()
        .map(|field| format!("{}: {}", field.name, field.ty))
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!("case {owner}::{} {{ {fields} }}", case.name))
}
