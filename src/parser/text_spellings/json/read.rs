//! Reading a parsed value. `text` and `nodes` are the fields of the `Json`, and
//! `node` is the number of the value in it, `0` for the whole. The two fields and
//! not the record, as a loop that changes a record does not lend it.

pub(super) const JSON_GET_SOURCE: &str = r#"
@id("MODULE.json_get")
fn json_get(text: borrow str, nodes: borrow Vec<i64>, node: i64, key: borrow str) -> Option<Json>
{
    let at = json_find(text, nodes, node, json_quoted(key));
    if at < 0 { None } else { Some(json_part(text, nodes, at)) }
}
"#;

pub(super) const JSON_HAS_SOURCE: &str = r#"
@id("MODULE.json_has")
fn json_has(text: borrow str, nodes: borrow Vec<i64>, node: i64, key: borrow str) -> bool
{
    json_find(text, nodes, node, json_quoted(key)) >= 0
}
"#;

pub(super) const JSON_FIELD_SOURCE: &str = r#"
@id("MODULE.json_field")
fn json_field(text: borrow str, nodes: borrow Vec<i64>, node: i64, key: borrow str) -> i64
{
    let at = json_find(text, nodes, node, json_quoted(key));
    if at < 0 { json_has_key(false) } else { at }
}
"#;

pub(super) const JSON_HAS_KEY_SOURCE: &str = r#"
@id("MODULE.json_has_key")
fn json_has_key(has_key: bool) -> i64
    requires has_key
{
    0
}
"#;

pub(super) const JSON_ITEM_SOURCE: &str = r#"
@id("MODULE.json_item")
fn json_item(text: borrow str, nodes: borrow Vec<i64>, node: i64, index: i64) -> i64
{
    let last = nodes[node * 3 + 2] + json_opens(text, nodes, node, false);
    let mut at = node + 1;
    let mut left = index;
    while left > 0 && at < last {
        at = nodes[at * 3 + 2];
        left = left - 1;
    }
    if left != 0 || at >= last { json_in_range(index, json_len(text, nodes, node)) } else { at }
}
"#;

pub(super) const JSON_IN_RANGE_SOURCE: &str = r#"
@id("MODULE.json_in_range")
fn json_in_range(index: i64, length: i64) -> i64
    requires index >= 0
    requires index < length
{
    0
}
"#;

pub(super) const JSON_OPENS_SOURCE: &str = r#"
@id("MODULE.json_opens")
fn json_opens(text: borrow str, nodes: borrow Vec<i64>, node: i64, object: bool) -> i64
{
    let first = json_byte(text, nodes[node * 3]);
    if object { json_is_object(first == 123) } else { json_is_array(first == 91) }
}
"#;

pub(super) const JSON_IS_ARRAY_SOURCE: &str = r#"
@id("MODULE.json_is_array")
fn json_is_array(is_array: bool) -> i64
    requires is_array
{
    0
}
"#;

pub(super) const JSON_IS_OBJECT_SOURCE: &str = r#"
@id("MODULE.json_is_object")
fn json_is_object(is_object: bool) -> i64
    requires is_object
{
    0
}
"#;

pub(super) const JSON_LEN_SOURCE: &str = r#"
@id("MODULE.json_len")
fn json_len(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> i64
{
    let step = if json_byte(text, nodes[node * 3]) == 123 { 1 } else { 0 };
    let last = nodes[node * 3 + 2];
    let mut at = node + 1;
    let mut count = 0;
    while at < last {
        at = nodes[(at + step) * 3 + 2];
        count = count + 1;
    }
    count
}
"#;

pub(super) const JSON_KEYS_SOURCE: &str = r#"
@id("MODULE.json_keys")
fn json_keys(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> Vec<string>
{
    let mut keys: Vec<string> = [];
    let last = nodes[node * 3 + 2] + json_opens(text, nodes, node, true);
    let mut at = node + 1;
    while at < last {
        keys.push(json_unquoted(json_text(text, nodes, at)));
        at = nodes[(at + 1) * 3 + 2];
    }
    keys
}
"#;

pub(super) const JSON_KIND_SOURCE: &str = r#"
@id("MODULE.json_kind")
fn json_kind(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> string
{
    let first = json_byte(text, nodes[node * 3]);
    if first == 123 { "object" }
    else if first == 91 { "array" }
    else if first == 34 { "string" }
    else if first == 110 { "null" }
    else if first == 116 || first == 102 { "bool" }
    else { "number" }
}
"#;

pub(super) const JSON_AS_STRING_SOURCE: &str = r#"
@id("MODULE.json_as_string")
fn json_as_string(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> Option<string>
{
    if json_byte(text, nodes[node * 3]) == 34 { Some(json_unquoted(json_text(text, nodes, node))) } else { None }
}
"#;

pub(super) const JSON_AS_I64_SOURCE: &str = r#"
@id("MODULE.json_as_i64")
fn json_as_i64(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> Option<i64>
{
    if json_byte(text, nodes[node * 3]) < 58 { string_to_i64(json_text(text, nodes, node)) } else { None }
}
"#;

pub(super) const JSON_AS_F64_SOURCE: &str = r#"
@id("MODULE.json_as_f64")
fn json_as_f64(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> Option<f64>
{
    if json_byte(text, nodes[node * 3]) < 58 { string_to_f64(json_text(text, nodes, node)) } else { None }
}
"#;

pub(super) const JSON_AS_BOOL_SOURCE: &str = r#"
@id("MODULE.json_as_bool")
fn json_as_bool(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> Option<bool>
{
    let first = json_byte(text, nodes[node * 3]);
    if first == 116 { Some(true) } else if first == 102 { Some(false) } else { None }
}
"#;

pub(super) const JSON_PART_SOURCE: &str = r#"
@id("MODULE.json_part")
fn json_part(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> Json
{
    let start = nodes[node * 3];
    let last = nodes[node * 3 + 2];
    let mut held: Vec<i64> = [];
    let mut at = node;
    while at < last {
        held.push(nodes[at * 3] - start);
        held.push(nodes[at * 3 + 1] - start);
        held.push(nodes[at * 3 + 2] - node);
        at = at + 1;
    }
    Json { text: json_text(text, nodes, node), nodes: held }
}
"#;

pub(super) const JSON_TEXT_SOURCE: &str = r#"
@id("MODULE.json_text")
fn json_text(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> string
{
    json_cut(text, nodes[node * 3], nodes[node * 3 + 1])
}
"#;

pub(super) const JSON_FIND_SOURCE: &str = r#"
@id("MODULE.json_find")
fn json_find(text: borrow str, nodes: borrow Vec<i64>, node: i64, name: string) -> i64
{
    if json_byte(text, nodes[node * 3]) != 123 { return -1; }
    let size = string_len(name);
    let last = nodes[node * 3 + 2];
    let mut at = node + 1;
    while at < last {
        if nodes[at * 3 + 1] - nodes[at * 3] == size && json_text(text, nodes, at) == name { return at + 1; }
        at = nodes[(at + 1) * 3 + 2];
    }
    -1
}
"#;

pub(super) const JSON_CUT_SOURCE: &str = r#"
@id("MODULE.json_cut")
fn json_cut(text: borrow str, from: i64, to: i64) -> string
{
    if str_len_bytes(text) > 131072 { return string_slice(string_from_str(text), from, to); }
    let bytes = str_as_bytes(text);
    let part = byte_range(bytes, usize_from_i64(from), usize_from_i64(to));
    string_from_utf8(part)
}
"#;

// Only the final marker belongs to json_fault. Its fixed punctuation and
// three decimal offsets bound this reverse search independently of the key.
pub(super) const JSON_MUST_SOURCE: &str = r#"
@id("MODULE.json_must")
fn json_must(text: borrow str) -> Json
{
    let value = match json_parse(text) { Ok(value) => value, Err(error) => {
        let mut marker = string_len(error) - 9;
        let detail = string_as_str(error);
        while marker > 0 && !json_has_word(detail, marker, str" at byte ") {
            marker = marker - 1;
        }
        let from = marker + 9;
        let valid = json_is_valid_json(string_to_i64(string_slice(error, from, string_find(error, " (line", from))).unwrap_or(0), false);
        return json_null();
    } };
    value
}
"#;

pub(super) const JSON_IS_VALID_JSON_SOURCE: &str = r#"
@id("MODULE.json_is_valid_json")
fn json_is_valid_json(byte: i64, is_valid_json: bool) -> i64
    requires is_valid_json
{
    0
}
"#;

pub(super) const JSON_STRING_AT_SOURCE: &str = r#"
@id("MODULE.json_string_at")
fn json_string_at(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> string
{
    match json_as_string(text, nodes, node) { Some(value) => value, None => string_from_i64(json_is_string(false)), }
}
"#;

pub(super) const JSON_I64_AT_SOURCE: &str = r#"
@id("MODULE.json_i64_at")
fn json_i64_at(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> i64
{
    match json_as_i64(text, nodes, node) { Some(value) => value, None => json_is_i64(false), }
}
"#;

pub(super) const JSON_F64_AT_SOURCE: &str = r#"
@id("MODULE.json_f64_at")
fn json_f64_at(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> f64
{
    match json_as_f64(text, nodes, node) { Some(value) => value, None => f64_from_i64(json_is_number(false)), }
}
"#;

pub(super) const JSON_BOOL_AT_SOURCE: &str = r#"
@id("MODULE.json_bool_at")
fn json_bool_at(text: borrow str, nodes: borrow Vec<i64>, node: i64) -> bool
{
    match json_as_bool(text, nodes, node) { Some(value) => value, None => json_is_bool(false) > 0, }
}
"#;

pub(super) const JSON_IS_STRING_SOURCE: &str = r#"
@id("MODULE.json_is_string")
fn json_is_string(is_string: bool) -> i64
    requires is_string
{
    0
}
"#;

pub(super) const JSON_IS_I64_SOURCE: &str = r#"
@id("MODULE.json_is_i64")
fn json_is_i64(is_i64: bool) -> i64
    requires is_i64
{
    0
}
"#;

pub(super) const JSON_IS_NUMBER_SOURCE: &str = r#"
@id("MODULE.json_is_number")
fn json_is_number(is_number: bool) -> i64
    requires is_number
{
    0
}
"#;

pub(super) const JSON_IS_BOOL_SOURCE: &str = r#"
@id("MODULE.json_is_bool")
fn json_is_bool(is_bool: bool) -> i64
    requires is_bool
{
    0
}
"#;

pub(super) const JSON_NEXT_SOURCE: &str = r#"
@id("MODULE.json_next")
fn json_next(nodes: borrow Vec<i64>, node: i64) -> i64
{
    nodes[node * 3 + 2]
}
"#;
