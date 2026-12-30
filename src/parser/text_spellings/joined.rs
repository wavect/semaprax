//! More provided functions of `split` (`docs/TEXT-TOOLKIT-V1.md`, provided
//! functions): `string_join`, `string_ends_with`, literal stripping, `string_repeat`,
//! `string_pad_left` and `string_pad_right`. Each is source over operations
//! every engine has, and a file gets only the ones it calls.

use super::split::Function;

pub(in crate::parser) const JOIN: &str = "string_join";
pub(in crate::parser) const ENDS_WITH: &str = "string_ends_with";

pub(in crate::parser) const STRIP_PREFIX: &str = "string_strip_prefix";
pub(in crate::parser) const STRIP_SUFFIX: &str = "string_strip_suffix";

/// The parts in order with `separator` between neighbours. No parts give `""`.
const JOIN_SOURCE: &str = r#"
@id("MODULE.string_join")
fn string_join(parts: borrow Vec<string>, separator: borrow str) -> string
{
    let mut joined = "";
    let mut first = true;
    for part in parts {
        if first {
            first = false;
        } else {
            joined = joined + separator;
        }
        joined = joined + part;
    }
    joined
}
"#;

/// Whether the last bytes of `text` are `suffix`. An empty suffix ends every
/// text. No slice is taken, since `from` may stand inside a character.
const ENDS_WITH_SOURCE: &str = r#"
@id("MODULE.string_ends_with")
fn string_ends_with(text: borrow str, suffix: borrow str) -> bool
{
    let whole = string_from_str(text);
    let end = string_from_str(suffix);
    let from = string_len(whole) - string_len(end);
    from >= 0 && string_find(whole, end, from) == from
}
"#;

/// `text` `count` times; zero times is `""`.
pub(in crate::parser) const REPEAT: &str = "string_repeat";
const REPEAT_SOURCE: &str = r#"
@id("MODULE.string_repeat")
fn string_repeat(text: borrow str, count: i64) -> string
    requires count >= 0
{
    let mut repeated = "";
    let mut made = 0;
    while made < count {
        repeated = repeated + text;
        made = made + 1;
    }
    repeated
}
"#;

/// `fill` in front of `text` as often as it fits into `width` characters, so a
/// fill of one character pads to exactly `width` and a longer text is returned
/// as it is. Each copy has a name: the Core Wasm text profile fails at run time
/// on `string_len_chars` of an unnamed copy.
const PAD_LEFT_SOURCE: &str = r#"
@id("MODULE.string_pad_left")
fn string_pad_left(text: borrow str, width: i64, fill: borrow str) -> string
    requires string_len(fill) > 0
{
    let filler = string_from_str(fill);
    let step = string_len_chars(filler);
    let whole = string_from_str(text);
    let mut size = string_len_chars(whole) + step;
    let mut padded = "";
    while size <= width {
        padded = padded + fill;
        size = size + step;
    }
    padded + text
}
"#;

/// `fill` behind `text`, counted as [`PAD_LEFT_SOURCE`] counts.
const PAD_RIGHT_SOURCE: &str = r#"
@id("MODULE.string_pad_right")
fn string_pad_right(text: borrow str, width: i64, fill: borrow str) -> string
    requires string_len(fill) > 0
{
    let filler = string_from_str(fill);
    let step = string_len_chars(filler);
    let mut padded = string_from_str(text);
    let mut size = string_len_chars(padded) + step;
    while size <= width {
        padded = padded + fill;
        size = size + step;
    }
    padded
}
"#;

const STRIP_PREFIX_SOURCE: &str = r#"
@id("MODULE.string_strip_prefix")
fn string_strip_prefix(text: borrow str, prefix: borrow str) -> string
{
    let whole = string_from_str(text);
    let mark = string_from_str(prefix);
    if string_len(mark) > 0 && string_starts_with(whole, mark) {
        return string_slice(whole, string_len(mark), string_len(whole));
    }
    whole
}
"#;

/// A candidate start can be inside a scalar. Check for an exact match
/// before slicing, as in string_ends_with.
const STRIP_SUFFIX_SOURCE: &str = r#"
@id("MODULE.string_strip_suffix")
fn string_strip_suffix(text: borrow str, suffix: borrow str) -> string
{
    let whole = string_from_str(text);
    let mark = string_from_str(suffix);
    let from = string_len(whole) - string_len(mark);
    if from >= 0 && string_len(mark) > 0 && string_find(whole, mark, from) == from {
        return string_slice(whole, 0, from);
    }
    whole
}
"#;

/// Name, the method that `method_calls` reads for it or `""`, and source.
pub(super) const FUNCTIONS: [Function; 7] = [
    (JOIN, "join", JOIN_SOURCE),
    (ENDS_WITH, "ends_with", ENDS_WITH_SOURCE),
    (REPEAT, "repeat", REPEAT_SOURCE),
    ("string_pad_left", "", PAD_LEFT_SOURCE),
    ("string_pad_right", "", PAD_RIGHT_SOURCE),
    (STRIP_PREFIX, "strip_prefix", STRIP_PREFIX_SOURCE),
    (STRIP_SUFFIX, "strip_suffix", STRIP_SUFFIX_SOURCE),
];
