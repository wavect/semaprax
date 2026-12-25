//! `string_words(text)`, also written `text.split_whitespace()` and
//! `text.words()`, and `string_count(text, part)`, also `text.count(part)`:
//! provided functions of [`super::split`] (`docs/TEXT-TOOLKIT-V1.md`, words and
//! occurrences; #3036).

use super::split::Function;

pub(in crate::parser) const WORDS: &str = "string_words";
pub(in crate::parser) const COUNT: &str = "string_count";

/// The parts between ASCII whitespace, a space or tab to carriage return as
/// `char_is_whitespace` reads. Such a byte is never part of a longer character,
/// so every word is whole. The next place of each separator is searched once and
/// kept until the pass goes by it, so the work is linear in the text, and a step
/// of the interpreter pays for a word instead of a byte. Tab, return, vertical
/// tab and form feed are rare and share `rest`.
const WORDS_SOURCE: &str = r#"
@id("MODULE.string_words") fn string_words(text: borrow str) -> Vec<string>
{
    let whole = string_from_str(text);
    let length = string_len(whole);
    let mut words = vec_with_capacity<string>(8usize);
    let mut room = 8;
    let mut made = 0;
    let mut space = 0 - 1;
    let mut line = 0 - 1;
    let mut rest = 0 - 1;
    let mut tab = 0 - 1;
    let mut ret = 0 - 1;
    let mut ver = 0 - 1;
    let mut form = 0 - 1;
    let mut start = 0;
    while start < length {
        if space < start {
            let found = string_find(whole, " ", start);
            space = if found < 0 { length } else { found };
        }
        if line < start {
            let found = string_find(whole, "\n", start);
            line = if found < 0 { length } else { found };
        }
        if rest < start {
            if tab < start {
                let found = string_find(whole, "\t", start);
                tab = if found < 0 { length } else { found };
            }
            if ret < start {
                let found = string_find(whole, "\r", start);
                ret = if found < 0 { length } else { found };
            }
            if ver < start {
                let found = string_find(whole, "\u{b}", start);
                ver = if found < 0 { length } else { found };
            }
            if form < start {
                let found = string_find(whole, "\u{c}", start);
                form = if found < 0 { length } else { found };
            }
            rest = if tab < ret { tab } else { ret };
            rest = if ver < rest { ver } else { rest };
            rest = if form < rest { form } else { rest };
        }
        let near = if space < line { space } else { line };
        let end = if rest < near { rest } else { near };
        if end > start {
            if made == room {
                words = vec_reserve_owned<string>(words, usize_from_i64(room));
                room = room + room;
            }
            words = vec_push<string>(words, string_slice(whole, start, end));
            made = made + 1;
        }
        start = end + 1;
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
