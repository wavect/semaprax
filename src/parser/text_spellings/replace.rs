//! `string_replace(text, from, to)`, also written `text.replace(from, to)`: a
//! function the compiler provides as source through the hook of
//! [`super::split`] (`docs/TEXT-TOOLKIT-V1.md`, replace and character
//! classes).
//!
//! Every occurrence of `from` is replaced, left to right, and a replacement
//! is not searched again: `"aaa"` with `"aa"` to `"b"` is `"ba"`. An empty
//! `from` is a contract failure. The text is read, not consumed.
//!
//! The result grows by the same-owner append `out = string_concat(out, …)`,
//! which the engines amortise, so the work is linear in the lengths of the
//! text and the result. `out = out + a + b` copies `out` at every occurrence.

use super::split::Function;

pub(in crate::parser) const REPLACE: &str = "string_replace";

const SOURCE: &str = r#"
@id("MODULE.string_replace")
fn string_replace(text: borrow str, from: borrow str, to: borrow str) -> string
    requires string_len(from) > 0
{
    let whole = string_from_str(text);
    let mark = string_from_str(from);
    let mut out = "";
    let mut start = 0;
    let mut found = string_find(whole, mark, 0);
    while found >= 0 {
        out = string_concat(out, string_slice(whole, start, found));
        out = string_concat(out, string_from_str(to));
        start = found + string_len(mark);
        found = string_find(whole, mark, start);
    }
    string_concat(out, string_slice(whole, start, string_len(whole)))
}
"#;

/// One row for each method spelling that means every occurrence. The hook
/// skips a row whose function the file holds already, so the source is
/// brought in once.
pub(super) const FUNCTIONS: [Function; 3] = [
    (REPLACE, "replace", SOURCE),
    (REPLACE, "replace_all", SOURCE),
    (REPLACE, "replaceAll", SOURCE),
];

/// Whether `method` is a spelling of [`REPLACE`].
pub(in crate::parser) fn is_method(method: &str) -> bool {
    FUNCTIONS.iter().any(|(_, spelled, _)| *spelled == method)
}
