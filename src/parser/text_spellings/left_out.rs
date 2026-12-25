//! `fmt` leaves the provided functions out of the file again
//! (`docs/TEXT-TOOLKIT-V1.md`, split and lines).
//!
//! ```text
//! parts = string_split(text, ",")        the file keeps the call
//! fn string_split(…) { … }               left out: the parser provides it
//! ```
//!
//! A function is left out only when a parse of the shorter text prints the
//! very text that holds it, so a function that the author changed or
//! commented stays, and so does one that the rest of the file does not call.
//! The place of an unchanged one is not kept: a file that an earlier `fmt`
//! left with one function written, before the others that the parser adds
//! behind it, is read as the program with all of them in the parser's order.
//! `println` and `eprintln` are kept by the same check (`printed_lines`), and
//! so are loop headers and map reads (`short_forms`), the fields of
//! `string_format` (`printed_fields`), `v.push(x);` and loop bodies without a
//! value (`grown`).

use crate::ast::Program;
use crate::lexer::Comments;

/// `full`, the text of `program` with every function and every write, as the
/// shortest text that is read as the same program: without each provided
/// function that the parser brings in again, and with `println`, loop headers
/// and map reads where the text spells one. `written` is the text with
/// everything of a source, `None` when that source does not parse.
pub(crate) fn left_out(
    program: &Program,
    comments: &Comments,
    full: String,
    written: impl Fn(&str) -> Option<String>,
) -> String {
    let (short, explicit) = without_provided(program, comments, full, &written);
    // The loops and map reads first, as a line may print one. Then the lines,
    // with `println(name)` for a copied name before the copy spelled.
    // Before both, the fields of `string_format`: a text with them written
    // back, six decimals without a precision and then with one, then the text
    // as it is. Each with growing pushes and loop bodies without a value first
    // (`grown`).
    let fields = [true, false].map(|implied| super::printed_fields::spelled(&short, implied));
    let starts: Vec<&str> = fields
        .iter()
        .flatten()
        .map(String::as_str)
        .chain([short.as_str()])
        .collect();
    let mut forms: Vec<String> = Vec::new();
    for start in starts {
        for named in [true, false] {
            if let Some(form) = super::short_forms::spelled(start, named) {
                forms.extend(super::grown::spelled(&form));
                forms.push(form);
            }
        }
        forms.extend(super::grown::spelled(start));
        forms.push(start.to_owned());
    }
    let mut tried = Vec::new();
    for base in forms {
        let lines = [true, false]
            .into_iter()
            .filter_map(|named| super::printed_lines::spelled(&base, named));
        for candidate in lines.chain([base.clone()]) {
            if candidate == short || tried.contains(&candidate) {
                continue;
            }
            if written(&candidate).as_deref() == Some(explicit.as_str()) {
                return candidate;
            }
            tried.push(candidate);
        }
    }
    short
}

/// `program` without the functions that `out` marks, when a parse of that
/// text prints `target`.
fn without(
    program: &Program,
    comments: &Comments,
    out: &[bool],
    target: &str,
    written: &impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let mut shorter = program.clone();
    let mut left = out.iter();
    shorter
        .functions
        .retain(|_| !left.next().copied().unwrap_or(false));
    let text = crate::format::comments::canonical_with_comments(&shorter, comments);
    (written(&text).as_deref() == Some(target)).then_some(text)
}

/// The text without the provided functions, and the text with everything that
/// it is read as.
fn without_provided(
    program: &Program,
    comments: &Comments,
    full: String,
    written: &impl Fn(&str) -> Option<String>,
) -> (String, String) {
    let rank = |index: usize| super::split::rank(&program.functions[index].name);
    let provided: Vec<bool> = (0..program.functions.len())
        .map(|index| rank(index).is_some())
        .collect();
    if !provided.contains(&true) {
        return (full.clone(), full);
    }
    if let Some(text) = without(program, comments, &provided, &full, written) {
        return (text, full);
    }
    // The same functions behind the file's own, in the order the parser adds
    // them: what the text without them is read as.
    let mut ordered = program.clone();
    ordered
        .functions
        .sort_by_key(|function| super::split::rank(&function.name).map_or(0, |rank| rank + 1));
    let moved = crate::format::comments::canonical_with_comments(&ordered, comments);
    if moved != full {
        let all: Vec<bool> = ordered
            .functions
            .iter()
            .map(|function| super::split::provides(&function.name))
            .collect();
        if let Some(text) = without(&ordered, comments, &all, &moved, written) {
            return (text, moved);
        }
    }
    // One of them is the author's: try each of the others, the last first, as
    // the parser puts a provided function behind the functions of the file.
    let mut out = vec![false; provided.len()];
    let mut shortest = None;
    for index in (0..provided.len()).rev().filter(|index| provided[*index]) {
        out[index] = true;
        match without(program, comments, &out, &full, written) {
            Some(text) => shortest = Some(text),
            None => out[index] = false,
        }
    }
    (shortest.unwrap_or_else(|| full.clone()), full)
}
