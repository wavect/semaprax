//! Building and changing a value. A change gives the two fields of the `Json`
//! apart, `json_set_text` and `json_set_nodes`, as a record that owns data is
//! assigned in its fields. `json_with` and `json_and` build one literal.

pub(super) const JSON_SET_TEXT_SOURCE: &str = r#"
@id("MODULE.json_set_text")
fn json_set_text(text: borrow str, nodes: borrow Vec<i64>, node: i64, key: borrow str, part: borrow str) -> string
{
    let name = json_quoted(key);
    let at = json_find(text, nodes, node, name);
    if at >= 0 { return json_joined(text, nodes[at * 3], nodes[at * 3 + 1], part); }
    let end = nodes[node * 3 + 1] - 1;
    let before = if nodes[node * 3 + 2] == node + 1 { json_quoted(key) + ":" } else { "," + json_quoted(key) + ":" };
    json_joined(text, end, end, before + string_from_str(part))
}
"#;

pub(super) const JSON_SET_NODES_SOURCE: &str = r#"
@id("MODULE.json_set_nodes")
fn json_set_nodes(nodes: own Vec<i64>, text: borrow str, node: i64, key: borrow str, part: borrow Vec<i64>) -> Vec<i64>
{
    let quoted = json_quoted(key);
    let size = string_len(quoted);
    let at = json_find(text, nodes, node, quoted);
    if at >= 0 {
        let from = nodes[at * 3];
        let to = nodes[at * 3 + 1];
        let last = nodes[at * 3 + 2];
        return json_spliced(nodes, from, to, at, last, part);
    }
    let next = nodes[node * 3 + 2] + json_opens(text, nodes, node, true);
    let end = nodes[node * 3 + 1] - 1;
    let start = if next == node + 1 { end } else { end + 1 };
    let name: Vec<i64> = [0, size + 1, 1];
    let mut named = json_spliced(nodes, start, end, next, next, name);
    named[next * 3 + 1] = start + size;
    json_spliced(named, start + size + 1, start + size + 1, next + 1, next + 1, part)
}
"#;

pub(super) const JSON_PUSH_TEXT_SOURCE: &str = r#"
@id("MODULE.json_push_text")
fn json_push_text(text: borrow str, nodes: borrow Vec<i64>, node: i64, part: borrow str) -> string
{
    let end = nodes[node * 3 + 1] - 1;
    let before = if nodes[node * 3 + 2] == node + 1 { "" } else { "," };
    json_joined(text, end, end, before + string_from_str(part))
}
"#;

pub(super) const JSON_PUSH_NODES_SOURCE: &str = r#"
@id("MODULE.json_push_nodes")
fn json_push_nodes(nodes: own Vec<i64>, text: borrow str, node: i64, part: borrow Vec<i64>) -> Vec<i64>
{
    let next = nodes[node * 3 + 2] + json_opens(text, nodes, node, false);
    let end = nodes[node * 3 + 1] - 1;
    json_spliced(nodes, if next == node + 1 { end } else { end + 1 }, end, next, next, part)
}
"#;

pub(super) const JSON_SPLICED_SOURCE: &str = r#"
@id("MODULE.json_spliced")
fn json_spliced(nodes: own Vec<i64>, from: i64, to: i64, first: i64, last: i64, part: borrow Vec<i64>) -> Vec<i64>
{
    let step = from + part[1] - to;
    let shift = first + part[2] - last;
    if from >= to && to == nodes[1] - 1 {
        nodes[1] = nodes[1] + step;
        nodes[2] = nodes[2] + shift;
        return json_moved(nodes, part, 0, from, first);
    }
    let mut held: Vec<i64> = [];
    let mut at = 0;
    while at < first {
        let around = nodes[at * 3 + 1] > to;
        held.push(nodes[at * 3]);
        held.push(if around { nodes[at * 3 + 1] + step } else { nodes[at * 3 + 1] });
        held.push(if around { nodes[at * 3 + 2] + shift } else { nodes[at * 3 + 2] });
        at = at + 1;
    }
    let both = json_moved(held, part, 0, from, first);
    json_moved(both, nodes, last, step, shift)
}
"#;

pub(super) const JSON_MOVED_SOURCE: &str = r#"
@id("MODULE.json_moved")
fn json_moved(nodes: own Vec<i64>, part: borrow Vec<i64>, first: i64, step: i64, shift: i64) -> Vec<i64>
{
    let count = i64_from_usize(part.len());
    let mut at = first * 3;
    while at < count {
        nodes.push(part[at] + step);
        nodes.push(part[at + 1] + step);
        nodes.push(part[at + 2] + shift);
        at = at + 3;
    }
    nodes
}
"#;

pub(super) const JSON_JOINED_SOURCE: &str = r#"
@id("MODULE.json_joined")
fn json_joined(text: borrow str, from: i64, to: i64, middle: borrow str) -> string
{
    json_cut(text, 0, from) + string_from_str(middle) + json_cut(text, to, str_len_bytes(text))
}
"#;

pub(super) const JSON_OBJECT_SOURCE: &str = r#"
@id("MODULE.json_object")
fn json_object() -> Json
{
    json_plain("{}")
}
"#;

pub(super) const JSON_ARRAY_SOURCE: &str = r#"
@id("MODULE.json_array")
fn json_array() -> Json
{
    json_plain("[]")
}
"#;

pub(super) const JSON_NULL_SOURCE: &str = r#"
@id("MODULE.json_null")
fn json_null() -> Json
{
    json_plain("null")
}
"#;

pub(super) const JSON_BOOL_SOURCE: &str = r#"
@id("MODULE.json_bool")
fn json_bool(value: bool) -> Json
{
    json_plain(if value { "true" } else { "false" })
}
"#;

pub(super) const JSON_I64_SOURCE: &str = r#"
@id("MODULE.json_i64")
fn json_i64(value: i64) -> Json
{
    json_plain(string_from_i64(value))
}
"#;

pub(super) const JSON_F64_SOURCE: &str = r#"
@id("MODULE.json_f64")
fn json_f64(value: f64) -> Json
    requires f64_abs(value) <= 1.7976931348623157e308
{
    json_plain(f64_shortest_text(value))
}
"#;

pub(super) const JSON_STRING_SOURCE: &str = r#"
@id("MODULE.json_string")
fn json_string(value: borrow str) -> Json
{
    json_plain(json_quoted(value))
}
"#;

pub(super) const JSON_PLAIN_SOURCE: &str = r#"
@id("MODULE.json_plain")
fn json_plain(text: string) -> Json
{
    let end = string_len(text);
    Json { text: text, nodes: [0, end, 1] }
}
"#;

pub(super) const JSON_WITH_SOURCE: &str = r#"
@id("MODULE.json_with")
fn json_with(value: own Json, key: borrow str, part: own Json) -> Json
{
    let held: Vec<i64> = value.nodes;
    let from: string = value.text;
    let text = json_set_text(from, held, 0, key, part.text);
    Json { text: text, nodes: json_set_nodes(held, from, 0, key, part.nodes) }
}
"#;

pub(super) const JSON_AND_SOURCE: &str = r#"
@id("MODULE.json_and")
fn json_and(value: own Json, part: own Json) -> Json
{
    let held: Vec<i64> = value.nodes;
    let from: string = value.text;
    let text = json_push_text(from, held, 0, part.text);
    Json { text: text, nodes: json_push_nodes(held, from, 0, part.nodes) }
}
"#;

pub(super) const JSON_VALUE_SOURCE: &str = r#"
@id("MODULE.json_value")
fn json_value(value: own Json) -> Json
{
    value
}
"#;
