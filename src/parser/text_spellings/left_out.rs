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
//! Last come `x += 1`, `a + b`, `Some(x)`, `v.len()` and their kin
//! (`small_forms`), `println("{x}")` (`captured_fields`) and the lines of a
//! line that is too long (`laid_out`).

use crate::ast::Program;
use crate::lexer::Comments;

/// `full`, the text of `program` with every function and every write, as the
/// shortest text that is read as the same program: without each provided
/// function that the parser brings in again, with `println`, loop headers
/// and map reads where the text spells one, with the small forms
/// (`small_forms`) and with a line that is too long broken at its blocks
/// (`laid_out`). `written` is the text with everything of a source, `None`
/// when that source does not parse. The result is a function of `program`
/// and `comments` alone: two files of one program are printed alike.
///
/// The parses of one file are bounded: two and one for each provided function
/// that the file writes (`without_provided`), 54 for the forms (`shortest`),
/// `small_forms::PARSES` for the small forms, fewer in a large file, and ten
/// for each kind of them with a place that does not fit, as many
/// for the lines with a template and one for the lines of the blocks, after
/// one for all of these at once. A file whose forms all fit takes two.
pub(crate) fn left_out(
    program: &Program,
    comments: &Comments,
    full: String,
    written: impl Fn(&str) -> Option<String>,
    source: &str,
) -> String {
    let candidate = without_json(program, source, comments, &full, &written);
    let (short, explicit) = match candidate {
        Some(text) => (text, full),
        None => without_provided(program, comments, full, &written),
    };
    let fits = |candidate: &str| written(candidate).as_deref() == Some(explicit.as_str());
    let short = shortest(short, &fits);
    // Then the small forms, and last the lines of the blocks, with the `0`
    // that a loop body on lines of its own may leave out (`grown`).
    let lines = |short: &str| {
        super::laid_out::spelled(short).map(|laid| super::grown::spelled(&laid).unwrap_or(laid))
    };
    // One parse where all of it fits: the text the steps below end with then.
    let every = super::small_forms::every(&short);
    if every != short {
        let laid = lines(&every).unwrap_or(every);
        if fits(&laid) {
            return laid;
        }
    }
    let short = super::small_forms::spelled(&short, &written, &explicit).unwrap_or(short);
    let short = super::small_forms::templates(&short, &written, &explicit).unwrap_or(short);
    let laid = lines(&short);
    match laid {
        Some(laid) if fits(&laid) => laid,
        _ => short,
    }
}

/// `short` with the forms that `printed_fields`, `short_forms`, `grown` and
/// `printed_lines` write back: the first of at most 54 texts (three starts,
/// six forms of each, three spellings of the lines) that `fits`.
fn shortest(short: String, fits: &impl Fn(&str) -> bool) -> String {
    // The loops and map reads first, as a line may print one. Then the lines,
    // with `println(name)` for a copied name before the copy spelled.
    // Before both, the fields of `string_format`: a text with them written
    // back, the shortest text of an `f64` as `{}` and then as its call, then the text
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
            if fits(&candidate) {
                return candidate;
            }
            tried.push(candidate);
        }
    }
    short
}

/// `program` without the functions that `out` marks, and without the type of
/// the provided ones when it marks all of those, when a parse of that text prints
/// `target`.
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
    if shorter
        .functions
        .iter()
        .all(|function| !super::json::holds(&function.name))
    {
        let id = json_type(&shorter.module);
        shorter.types.retain(|ty| ty.stable_id != id);
    }
    let text = crate::format::comments::canonical_with_comments(&shorter, comments);
    let fits = |candidate: &str| written(candidate).as_deref() == Some(target);
    if shorter
        .functions
        .iter()
        .any(crate::ast::quantifiers::is_check)
    {
        return super::quantified::checked(text, |candidate, _| fits(candidate)).ok();
    }
    fits(&text).then_some(text)
}

/// The identity of the provided type `Json` in `module`.
fn json_type(module: &str) -> String {
    format!("{module}.{}", super::json::NAME)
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
    let id = json_type(&program.module);
    if !provided.contains(&true) && program.types.iter().all(|ty| ty.stable_id != id) {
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

/// A lowered match reads fields of ResultOfJsonOrString or OptionOfJson.
/// Dropping their declarations alone makes that spelling invalid. Instead
/// propose the file's functions before the lowering, with the original match
/// and prelude types. Require exact agreement including generated names,
/// comments and declaration order before omitting any supplied source.
fn without_json(
    program: &Program,
    source: &str,
    comments: &Comments,
    full: &str,
    written: &impl Fn(&str) -> Option<String>,
) -> Option<String> {
    if !program
        .functions
        .iter()
        .any(|f| super::json::holds(&f.name))
    {
        return None;
    }
    let mut shorter = program.clone();
    shorter
        .types
        .retain(|ty| !matches!(ty.name.as_str(), "ResultOfJsonOrString" | "OptionOfJson"));
    let out: Vec<_> = shorter
        .functions
        .iter()
        .map(|f| super::split::provides(&f.name))
        .collect();
    if let Some(text) = without(&shorter, comments, &out, full, written) {
        return Some(text);
    }

    // The parser rewrites a JSON loop, match or question mark even before
    // type inference. Keep its source spelling when the expanded fields
    // cannot stand alone. Supply the same defaults as the ordinary printer
    // and still run the layout and small-form passes on this candidate.
    let (authored, tokens) =
        crate::parse_with_tokens(source, std::path::Path::new(&program.path)).ok()?;
    let mut text = source.trim_end().to_owned();
    if let Some(main) = authored
        .functions
        .iter()
        .find(|f| f.name == "main" && !f.explicit_id)
    {
        let id = format!("{}.main", authored.module);
        if program
            .functions
            .iter()
            .any(|f| f.name == "main" && f.stable_id == id)
        {
            let at = main.span.start;
            if !text.get(at..)?.starts_with("fn") {
                return None;
            }
            text.insert_str(at, &format!("@id(\"{id}\")\n"));
        }
    }
    if !matches!(&tokens.first()?.kind, crate::lexer::TokenKind::Ident(word) if word == "module") {
        text.insert_str(0, &format!("module {};\n\n", authored.module));
    }
    text.push('\n');
    (written(&text).as_deref() == Some(full)).then_some(text)
}
