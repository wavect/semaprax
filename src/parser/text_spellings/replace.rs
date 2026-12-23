//! `string_replace(text, from, to)`, also written `text.replace(from, to)`: a
//! function the compiler provides as source through the hook of
//! [`super::split`] (`docs/TEXT-TOOLKIT-V1.md`, replace and character
//! classes).
//!
//! Every occurrence of `from` is replaced, left to right, and a replacement
//! is not searched again: `"aaa"` with `"aa"` to `"b"` is `"ba"`. An empty
//! `from` is a contract failure. The text is read, not consumed.

pub(in crate::parser) const REPLACE: &str = "string_replace";

/// The method spellings of other languages that mean every occurrence.
const METHODS: &[&str] = &["replace", "replace_all", "replaceAll"];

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
        out = out + string_slice(whole, start, found) + string_from_str(to);
        start = found + string_len(mark);
        found = string_find(whole, mark, start);
    }
    out + string_slice(whole, start, string_len(whole))
}
"#;

pub(in crate::parser) const ROW: (&str, &[&str], &str) = (REPLACE, METHODS, SOURCE);

/// Whether `method` is a spelling of [`REPLACE`].
pub(in crate::parser) fn is_method(method: &str) -> bool {
    METHODS.contains(&method)
}
