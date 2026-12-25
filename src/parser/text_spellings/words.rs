//! `string_words(text)`, also written `text.split_whitespace()` and
//! `text.words()`, and `string_count(text, part)`, also `text.count(part)`:
//! provided functions of [`super::split`] (`docs/TEXT-TOOLKIT-V1.md`, words and
//! occurrences; #3036).

use super::split::Function;

pub(in crate::parser) const WORDS: &str = "string_words";
pub(in crate::parser) const COUNT: &str = "string_count";

/// The runs of bytes between ASCII whitespace, a space or tab to carriage
/// return as `char_is_whitespace` reads. Such a byte is never part of a longer
/// character, so every word is whole. The first pass counts, because a vector
/// has a fixed room.
const WORDS_SOURCE: &str = r#"
@id("MODULE.string_words")
fn string_words(text: borrow str) -> Vec<string>
{
    let whole = string_from_str(text);
    let length = string_len(whole);
    let mut total = 0;
    let mut inside = false;
    let mut at = 0;
    while at < length {
        let byte = string_byte_at(whole, at);
        let blank = byte == 32 || byte > 8 && byte < 14;
        total = if blank || inside { total } else { total + 1 };
        inside = !blank;
        at = at + 1;
    }
    let mut words = vec_with_capacity<string>(usize_from_i64(total));
    let mut start = 0;
    let mut end = 0;
    while end < length {
        let byte = string_byte_at(whole, end);
        if byte == 32 || byte > 8 && byte < 14 {
            if end > start {
                words = vec_push<string>(words, string_slice(whole, start, end));
            }
            start = end + 1;
        }
        end = end + 1;
    }
    if length > start {
        words = vec_push<string>(words, string_slice(whole, start, length));
    }
    words
}
"#;

/// How often `part` stands in `text`, left to right without overlap: `"aaaa"`
/// holds `"aa"` twice.
const COUNT_SOURCE: &str = r#"
@id("MODULE.string_count")
fn string_count(text: borrow str, part: borrow str) -> i64
    requires string_len(part) > 0
{
    let whole = string_from_str(text);
    let mark = string_from_str(part);
    let step = string_len(mark);
    let mut total = 0;
    let mut found = string_find(whole, mark, 0);
    while found >= 0 {
        total = total + 1;
        found = string_find(whole, mark, found + step);
    }
    total
}
"#;

/// One row for each method spelling, as `string_replace` has.
pub(super) const FUNCTIONS: [Function; 3] = [
    (WORDS, "split_whitespace", WORDS_SOURCE),
    (WORDS, "words", WORDS_SOURCE),
    (COUNT, "count", COUNT_SOURCE),
];
