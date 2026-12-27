//! `json_parse(text)` and what it calls.
//!
//! One pass over the bytes. `out` gets the compact text in runs of at most a few
//! kilobytes, as each join copies it; `nodes` gets the start, the end and the next
//! node of every value and key. The keys of the open objects wait in `names`, and
//! an object looks for two equal ones when it closes. A scan that finds no end
//! answers `-1` less the byte that is wrong.
//!
//! Keep parse-only programs independent of json_cut and the Wasm byte-range
//! descriptor. Slice a named str directly for the first two narrow tokens
//! (one object member). Some engines validate the complete view on a read.
//! Switch once to a stable owner on the third token to bound those scans.
//! Wide documents keep the existing owned path. The limit precedes both.

pub(super) const JSON_PARSE_SOURCE: &str = r#"
@id("MODULE.json_parse")
fn json_parse(text: borrow str) -> Result<Json, string>
{
    let size = str_len_bytes(text);
    if size > 4194304 { return Err(json_fault(text, 4194304, "the text is longer than 4194304 bytes")); }
    let wide = size > 131072;
    let mut whole = if wide { string_from_str(text) } else { "" };
    let mut pieces = 0;
    let mut out = "";
    let mut tail = "";
    let mut length = 0;
    let mut nodes: Vec<i64> = [];
    let mut open: Vec<i64> = [];
    let mut opened: Vec<i64> = [];
    let mut firsts: Vec<i64> = [];
    let mut names: Vec<string> = [];
    let mut places: Vec<i64> = [];
    let mut wants = 0;
    let mut at = json_past_space(text, 0);
    while at < size || wants < 4 || open.len() > 0usize {
        let code = json_byte(text, at);
        let depth = open.len();
        let top = if depth > 0usize { open[depth - 1usize] } else { -1 };
        let first = if depth > 0usize { firsts[depth - 1usize] } else { 0 };
        let object = if depth > 0usize { json_byte(text, opened[depth - 1usize]) == 123 } else { false };
        if wants == 1 && code == 93 || wants == 2 && code == 125 || wants == 4 && top >= 0 && code == (if object { 125 } else { 93 }) {
            if object {
                let twice = json_twice(names, first);
                if twice >= 0 { return Err(json_fault(text, places[twice], "the key " + string_slice(names[twice], 0, string_len(names[twice])) + " stands twice in one object")); }
                while i64_from_usize(names.len()) > first {
                    names.pop();
                    places.pop();
                }
            }
            tail += if object { "}" } else { "]" };
            length += 1;
            nodes[top * 3 + 1] = length;
            nodes[top * 3 + 2] = i64_from_usize(nodes.len()) / 3;
            open.pop();
            opened.pop();
            firsts.pop();
            wants = 4;
            at += 1;
        } else if wants == 4 {
            if top < 0 { return Err(json_fault(text, at, "expected the end of the text")); }
            if code != 44 { return Err(json_fault(text, at, if object { "expected `,` or `}`" } else { "expected `,` or `]`" })); }
            tail += ",";
            length += 1;
            wants = if object { 3 } else { 0 };
            at += 1;
        } else if (wants == 2 || wants == 3) && code != 34 {
            return Err(json_fault(text, at, if wants == 2 { "expected a key or `}`" } else { "expected a key" }));
        } else {
            let start = length;
            let node = i64_from_usize(nodes.len()) / 3;
            nodes.push(start);
            if code == 123 || code == 91 {
                if open.len() == 128usize { return Err(json_fault(text, at, "more than 128 values inside each other")); }
                open.push(node);
                opened.push(at);
                firsts.push(i64_from_usize(names.len()));
                tail += if code == 123 { "{" } else { "[" };
                length += 1;
                wants = if code == 123 { 2 } else { 1 };
                nodes.push(start);
                nodes.push(node);
                at += 1;
            } else {
                let end = if code == 34 { json_string_end(text, at) } else { json_plain_end(text, at) };
                if end < 0 {
                    return Err(json_fault(text, -1 - end, json_reason(text, at, -1 - end)));
                }
                if !wide && pieces == 2 { whole = string_from_str(text); }
                pieces += 1;
                let piece = if wide || pieces > 2 { string_slice(whole, at, end) } else { string_slice(string_from_str(text), at, end) };
                let done = if code == 34 { json_plain_string(piece) } else { json_plain_number(piece) };
                if string_is_empty(done) { return Err(json_fault(text, at, "a number outside f64")); }
                length += string_len(done);
                nodes.push(length);
                nodes.push(node + 1);
                if wants == 2 || wants == 3 {
                    if i64_from_usize(names.len()) - first == 65536 { return Err(json_fault(text, at, "more than 65536 keys in one object")); }
                    names.push(string_slice(done, 0, string_len(done)));
                    places.push(at);
                    at = json_past_space(text, end);
                    if json_byte(text, at) != 58 { return Err(json_fault(text, at, "expected `:`")); }
                    tail += done + ":";
                    length += 1;
                    wants = 0;
                    at += 1;
                } else {
                    tail += done;
                    at = end;
                    wants = 4;
                }
            }
        }
        if string_len(tail) > 4096 {
            out += tail;
            tail = "";
        }
        at = json_past_space(text, at);
    }
    out += tail;
    Ok(Json { text: out, nodes: nodes })
}
"#;

pub(super) const JSON_TWICE_SOURCE: &str = r#"
@id("MODULE.json_twice")
fn json_twice(names: borrow Vec<string>, first: i64) -> i64
{
    let count = i64_from_usize(names.len());
    let mut seen = map_new<string, i64>(usize_from_i64(if count - first < 9 { 1 } else { count - first }));
    let mut at = first;
    while at < count {
        if count - first < 9 {
            let mut before = first;
            while before < at {
                if names[before] == names[at] { return at; }
                before += 1;
            }
        } else {
            if map_contains<string, i64>(seen, names[at]) { return at; }
            seen = map_insert<string, i64>(seen, names[at], 1);
        }
        at += 1;
    }
    -1
}
"#;

pub(super) const JSON_FAULT_SOURCE: &str = r#"
@id("MODULE.json_fault")
fn json_fault(text: borrow str, at: i64, what: string) -> string
{
    let mut line = 1;
    let mut column = 1;
    let mut i = 0;
    while i < at {
        let code = json_byte(text, i);
        if code == 10 {
            line += 1;
            column = 1;
        } else if code < 128 || code >= 192 {
            column += 1;
        }
        i += 1;
    }
    what + " at byte " + string_from_i64(at) + " (line " + string_from_i64(line) + ", column " + string_from_i64(column) + ")"
}
"#;

pub(super) const JSON_REASON_SOURCE: &str = r#"
@id("MODULE.json_reason")
fn json_reason(text: borrow str, start: i64, at: i64) -> string
{
    let first = json_byte(text, start);
    let code = json_byte(text, at);
    if first == 34 {
        if code < 0 { "expected `\"`, as the text that starts at byte " + string_from_i64(start) + " is open" }
        else if code < 32 { "a control character inside a text" }
        else if json_byte(text, at + 1) == 117 && json_unit(text, at) >= 0 { "half of a UTF-16 pair" }
        else { "an unknown escape" }
    } else if first == 45 || first >= 48 && first <= 57 {
        if code >= 48 && code <= 57 { "a digit after a leading zero" } else { "expected a digit" }
    } else {
        "expected a value"
    }
}
"#;

pub(super) const JSON_PAST_SPACE_SOURCE: &str = r#"
@id("MODULE.json_past_space")
fn json_past_space(text: borrow str, start: i64) -> i64
{
    let mut at = start;
    let mut code = json_byte(text, at);
    while code == 32 || code == 10 || code == 13 || code == 9 {
        at += 1;
        code = json_byte(text, at);
    }
    at
}
"#;

pub(super) const JSON_PLAIN_END_SOURCE: &str = r#"
@id("MODULE.json_plain_end")
fn json_plain_end(text: borrow str, start: i64) -> i64
{
    let first = json_byte(text, start);
    if first == 116 && json_has_word(text, start, "true") || first == 110 && json_has_word(text, start, "null") {
        return start + 4;
    }
    if first == 102 && json_has_word(text, start, "false") { return start + 5; }
    if first != 45 && (first < 48 || first > 57) { return -1 - start; }
    let whole = if first == 45 { start + 1 } else { start };
    let mut end = json_digits_end(text, whole);
    if end < 0 { return end; }
    if json_byte(text, whole) == 48 && end > whole + 1 { return -2 - whole; }
    if json_byte(text, end) == 46 {
        end = json_digits_end(text, end + 1);
        if end < 0 { return end; }
    }
    let mark = json_byte(text, end);
    if mark == 101 || mark == 69 {
        let sign = json_byte(text, end + 1);
        end = json_digits_end(text, if sign == 43 || sign == 45 { end + 2 } else { end + 1 });
    }
    end
}
"#;

pub(super) const JSON_HAS_WORD_SOURCE: &str = r#"
@id("MODULE.json_has_word")
fn json_has_word(text: borrow str, start: i64, word: borrow str) -> bool
{
    let mut at = 0;
    while json_byte(word, at) >= 0 {
        if json_byte(text, start + at) != json_byte(word, at) { return false; }
        at += 1;
    }
    true
}
"#;

pub(super) const JSON_DIGITS_END_SOURCE: &str = r#"
@id("MODULE.json_digits_end")
fn json_digits_end(text: borrow str, start: i64) -> i64
{
    let mut at = start;
    let mut code = json_byte(text, at);
    while code >= 48 && code <= 57 {
        at += 1;
        code = json_byte(text, at);
    }
    if at == start { -1 - start } else { at }
}
"#;

pub(super) const JSON_STRING_END_SOURCE: &str = r#"
@id("MODULE.json_string_end")
fn json_string_end(text: borrow str, start: i64) -> i64
{
    let mut at = start + 1;
    let mut code = json_byte(text, at);
    while code != 34 {
        if code < 32 { return -1 - at; }
        if code == 92 {
            let next = json_byte(text, at + 1);
            if next == 117 {
                let unit = json_unit(text, at);
                if unit < 0 || unit >= 56320 && unit < 57344 { return -1 - at; }
                if unit >= 55296 && unit < 56320 {
                    let low = json_unit(text, at + 6);
                    if low < 56320 || low >= 57344 { return -1 - at; }
                    at += 6;
                }
                at += 6;
            } else if next == 34 || next == 92 || next == 47 || next == 98 || next == 102 || next == 110 || next == 114 || next == 116 {
                at += 2;
            } else {
                return -1 - at;
            }
        } else {
            at += 1;
        }
        code = json_byte(text, at);
    }
    at + 1
}
"#;

pub(super) const JSON_PLAIN_NUMBER_SOURCE: &str = r#"
@id("MODULE.json_plain_number")
fn json_plain_number(piece: borrow str) -> string
{
    if !str_contains(piece, str".") && !str_contains(piece, str"e") && !str_contains(piece, str"E") || str_starts_with(piece, str"f") || str_starts_with(piece, str"t") {
        return string_from_str(piece);
    }
    match string_to_f64(piece) {
        Some(x) => if f64_abs(x) <= 1.7976931348623157e308 { f64_shortest_text(x) } else { "" },
        None => "",
    }
}
"#;

pub(super) const JSON_PLAIN_STRING_SOURCE: &str = r#"
@id("MODULE.json_plain_string")
fn json_plain_string(piece: borrow str) -> string
{
    if str_contains(piece, str"\\") {
        json_quoted(json_unquoted(piece))
    } else {
        string_from_str(piece)
    }
}
"#;

pub(super) const JSON_QUOTED_SOURCE: &str = r#"
@id("MODULE.json_quoted")
fn json_quoted(text: borrow str) -> string
{
    let whole = string_from_str(text);
    let size = string_len(whole);
    let mut out = "\"";
    let mut from = 0;
    let mut at = 0;
    while at < size {
        let code = string_byte_at(whole, at);
        if code < 32 || code == 34 || code == 92 {
            out += string_slice(whole, from, at);
            out += if code == 34 { "\\\"" } else if code == 92 { "\\\\" } else if code == 10 { "\\n" } else if code == 13 { "\\r" } else if code == 9 { "\\t" } else if code == 8 { "\\b" } else if code == 12 { "\\f" } else {
                let digits = "0123456789abcdef";
                let low = code % 16;
                (if code < 16 { "\\u000" } else { "\\u001" }) + string_slice(digits, low, low + 1)
            };
            from = at + 1;
        }
        at += 1;
    }
    out += string_slice(whole, from, size);
    out += "\"";
    out
}
"#;

pub(super) const JSON_UNQUOTED_SOURCE: &str = r#"
@id("MODULE.json_unquoted")
fn json_unquoted(piece: borrow str) -> string
{
    let whole = string_from_str(piece);
    let size = string_len(whole) - 1;
    let mut out = "";
    let mut tail = "";
    let mut length = 0;
    let mut from = 1;
    let mut at = string_find(whole, "\\", 1);
    while at >= 0 {
        out += string_slice(whole, from, at);
        let next = string_byte_at(whole, at + 1);
        if next == 117 {
            let unit = json_unit(piece, at);
            if unit >= 55296 && unit < 56320 {
                out += string_from_char(char_from_i64((unit - 55296) * 1024 + json_unit(piece, at + 6) - 56320 + 65536));
                at += 12;
            } else {
                out += string_from_char(char_from_i64(unit));
                at += 6;
            }
        } else {
            let code = if next == 110 { 10 } else if next == 114 { 13 } else if next == 116 { 9 } else if next == 98 { 8 } else if next == 102 { 12 } else { next };
            out += string_from_char(char_from_i64(code));
            at += 2;
        }
        from = at;
        at = string_find(whole, "\\", from);
    }
    out += string_slice(whole, from, size);
    out
}
"#;

pub(super) const JSON_UNIT_SOURCE: &str = r#"
@id("MODULE.json_unit")
fn json_unit(text: borrow str, start: i64) -> i64
{
    if json_byte(text, start) != 92 || json_byte(text, start + 1) != 117 { return -1; }
    let mut unit = 0;
    let mut at = start + 2;
    while at < start + 6 {
        let code = json_byte(text, at);
        let digit = if code >= 48 && code <= 57 { code - 48 } else if code >= 97 && code <= 102 { code - 87 } else if code >= 65 && code <= 70 { code - 55 } else { -1 };
        if digit < 0 { return -1; }
        unit = unit * 16 + digit;
        at += 1;
    }
    unit
}
"#;

pub(super) const JSON_BYTE_SOURCE: &str = r#"
@id("MODULE.json_byte")
fn json_byte(text: borrow str, at: i64) -> i64
{
    match str_byte_at(text, at as usize) { Some(byte) => i64_from_u8(byte), None => -1, }
}
"#;
