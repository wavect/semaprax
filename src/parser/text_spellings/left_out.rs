//! `fmt` leaves the provided functions out of the file again
//! (`docs/TEXT-TOOLKIT-V1.md`, split and lines).
//!
//! ```text
//! parts = string_split(text, ",")        the file keeps the call
//! fn string_split(…) { … }               left out: the parser provides it
//! ```
//!
//! A function is left out only when a parse of the shorter text prints the
//! very text that holds it, so a function that the author changed, moved or
//! commented stays, and so does one that the rest of the file does not call.
//! `println` and `eprintln` are kept by the same check (`printed_lines`), and
//! so are loop headers and map reads (`short_forms`).

use crate::ast::Program;
use crate::lexer::Comments;

/// `full`, the text of `program` with every function and every write, as the
/// shortest text that is read as the same program: without each provided
/// function that the parser brings in again, and with `println`, loop headers
/// and map reads where the text spells one. `written` is the text with everything of a source, `None` when
/// that source does not parse.
pub(crate) fn left_out(
    program: &Program,
    comments: &Comments,
    full: String,
    written: impl Fn(&str) -> Option<String>,
) -> String {
    let explicit = full.clone();
    let short = without_provided(program, comments, full, &written);
    // The loops and map reads first, as a line may print one. Then the lines,
    // with `println(name)` for a copied name before the copy spelled.
    let forms = [true, false]
        .into_iter()
        .filter_map(|named| super::short_forms::spelled(&short, named));
    let mut tried = Vec::new();
    for base in forms.chain([short.clone()]) {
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

fn without_provided(
    program: &Program,
    comments: &Comments,
    full: String,
    written: &impl Fn(&str) -> Option<String>,
) -> String {
    let provided: Vec<bool> = program
        .functions
        .iter()
        .map(|function| super::split::provides(&function.name))
        .collect();
    if !provided.contains(&true) {
        return full;
    }
    let without = |out: &[bool]| {
        let mut shorter = program.clone();
        let mut left = out.iter();
        shorter
            .functions
            .retain(|_| !left.next().copied().unwrap_or(false));
        let text = crate::format::comments::canonical_with_comments(&shorter, comments);
        (written(&text).as_deref() == Some(full.as_str())).then_some(text)
    };
    if let Some(text) = without(&provided) {
        return text;
    }
    // One of them is the author's: try each of the others, the last first, as
    // the parser puts a provided function behind the functions of the file.
    let mut out = vec![false; provided.len()];
    let mut shortest = None;
    for index in (0..provided.len()).rev().filter(|index| provided[*index]) {
        out[index] = true;
        match without(&out) {
            Some(text) => shortest = Some(text),
            None => out[index] = false,
        }
    }
    shortest.unwrap_or(full)
}
