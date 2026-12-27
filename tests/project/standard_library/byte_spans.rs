//! Focused source, graph, and cross-backend regressions for the additive
//! `std.bytes` span cursors: ASCII trimming and delimiter-separated fields.
//! Every operation is a borrowed-view offset computation with no allocation.

use semaprax::{format, graph, parse};

const LIBRARY: &str = include_str!("../../../std/bytes/src/bytes.spx");

fn source(main: &str) -> String {
    format!(
        "{}\n{main}\n",
        LIBRARY.replacen("module std.bytes;", "module app;", 1)
    )
}

const FIXTURE: super::CheckedMain = super::CheckedMain::new("std-bytes-spans", source);

#[test]
fn byte_spans_execute_on_all_three_backends() {
    super::run_examples_and_conformance(
        super::packages()
            .into_iter()
            .filter(|p| p.module == "std.bytes")
            .collect(),
    );
}

#[test]
fn byte_span_walk_preserves_empty_fields_and_trims_only_ascii_space() {
    FIXTURE.returns(
        r#"
@id("app.main")
fn main() -> i64
{
    let line = [32u8, 97u8, 44u8, 44u8, 98u8, 9u8];
    let view = array_as_slice(line);
    let bounds = trim_start(view) == 1usize && trim_end(view) == 5usize;
    let first = field_end(view, 0usize, 44u8) == 2usize && field_start(view, 0usize, 44u8) == 3usize;
    let empty = field_end(view, 3usize, 44u8) == 3usize && field_start(view, 3usize, 44u8) == 4usize;
    let last = field_end(view, 4usize, 44u8) == 6usize && field_start(view, 4usize, 44u8) == 6usize;
    let counted = field_count(view, 44u8) == 3usize;
    let blank = [32u8, 9u8];
    let empty_view = byte_range(view, 6usize, 6usize);
    let blankness = is_blank(array_as_slice(blank)) && is_blank(empty_view) && !is_blank(view);
    if bounds && first && empty && last && counted && blankness { 0 } else { 1 }
}
"#,
        "0",
    );
}

#[test]
fn byte_span_cursors_reject_a_start_beyond_the_view() {
    for main in [
        r#"
@id("app.main")
fn main() -> i64
{
    let line = [97u8, 44u8];
    let view = array_as_slice(line);
    if field_end(view, 3usize, 44u8) == 2usize { 0 } else { 1 }
}
"#,
        r#"
@id("app.main")
fn main() -> i64
{
    let line = [97u8, 44u8];
    let view = array_as_slice(line);
    if field_start(view, 3usize, 44u8) == 2usize { 0 } else { 1 }
}
"#,
    ] {
        FIXTURE.fails_contract(main);
    }
}

#[test]
fn byte_strided_layout_rejects_overflow_and_accepts_empty_end() {
    FIXTURE.returns(
        r#"
@id("app.main")
fn main() -> i64
{
    let data = [1u8, 2u8, 3u8, 4u8, 5u8, 6u8, 7u8, 8u8];
    let view = array_as_slice(data);
    let max = 18446744073709551615usize;
    let valid = strided_layout(view, 8usize, 1usize, 0usize, 8usize) && strided_layout(view, 0usize, 4usize, 2usize, 4usize);
    let denied = !strided_layout(view, max, 1usize, 1usize, 4usize) && !strided_layout(view, 0usize, max, 2usize, 4usize) && !strided_layout(view, 0usize, 1usize, max, 4usize) && !strided_layout(view, 0usize, 0usize, 0usize, 4usize) && !strided_layout(view, 0usize, 1usize, 1usize, 0usize);
    if valid && denied { 0 } else { 1 }
}
"#,
        "0",
    );
}

#[test]
fn byte_signed_and_strided_reject_invalid_reads() {
    for expression in [
        "read_i32_le(view, 5usize)",
        "read_i32_be(view, 18446744073709551615usize)",
        "read_strided_u16_be(view, 0usize, 2usize, 4usize, 4usize)",
        "read_strided_u16_le(view, 5usize, 2usize, 2usize, 0usize)",
        "read_strided_i32_le(view, 0usize, 0usize, 1usize, 0usize)",
        "read_strided_i32_be(view, 0usize, 18446744073709551615usize, 2usize, 0usize)",
        "read_i64_le(view, 1usize)",
        "read_i64_be(view, 18446744073709551615usize)",
        "read_strided_u32_le(view, 0usize, 4usize, 2usize, 2usize)",
        "read_strided_i64_be(view, 0usize, 0usize, 1usize, 0usize)",
        "read_strided_i64_le(view, 0usize, 8usize, 2usize, 0usize)",
    ] {
        let main = format!(
            r#"
@id("app.main")
fn main() -> i64
{{
    let data = [0u8; 8];
    let view = array_as_slice(data);
    {expression}
}}
"#
        );
        FIXTURE.fails_contract(&main);
    }
}

#[test]
fn byte_span_graph_keeps_borrowed_views_out_of_every_owned_inventory() {
    let canonical = FIXTURE.canonical(
        r#"
@id("app.main")
fn main() -> i64
{
    let line = [97u8, 44u8, 98u8];
    let view = array_as_slice(line);
    if field_count(view, 44u8) == 2usize && trim_start(view) == 0usize { 0 } else { 1 }
}
"#,
    );
    let program = parse(&canonical, "std-bytes-spans-graph.spx").unwrap();
    let json = graph::to_json(&program).expect("span graph serializes");
    graph::verify_json(&program, &json).expect("derived span graph independently replays");
    let document: serde_json::Value = serde_json::from_str(&json).unwrap();
    for id in [
        "std.bytes.index_of",
        "std.bytes.trim_start",
        "std.bytes.trim_end",
        "std.bytes.is_blank",
        "std.bytes.field_end",
        "std.bytes.field_start",
        "std.bytes.field_count",
        "std.bytes.read_i32_le",
        "std.bytes.read_i32_be",
        "std.bytes.read_strided_u16_le",
        "std.bytes.read_strided_u16_be",
        "std.bytes.read_strided_i32_le",
        "std.bytes.read_strided_i32_be",
        "std.bytes.read_i64_le",
        "std.bytes.read_i64_be",
        "std.bytes.strided_layout",
        "std.bytes.read_strided_u32_le",
        "std.bytes.read_strided_u32_be",
        "std.bytes.read_strided_i64_le",
        "std.bytes.read_strided_i64_be",
    ] {
        let node = document["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == id)
            .unwrap_or_else(|| panic!("missing node {id}"));
        if matches!(id, "std.bytes.index_of" | "std.bytes.field_end") {
            let serialized = node.to_string();
            assert!(serialized.contains("core.bytes.prefix-class"), "{id}");
            assert!(!serialized.contains("core.bytes.copy"), "{id}");
        }
        assert_eq!(node["params"][0]["ownership_mode"], "borrow", "{id}");
        assert_eq!(node["result"]["ownership_mode"], "value", "{id}");
        assert_eq!(
            node["cleanup"]["schema"], "semaprax.cleanup-plan.v2",
            "{id}"
        );
        assert!(
            node["cleanup"]["entry_state"]["live_owned_parameters"]
                .as_array()
                .unwrap()
                .is_empty(),
            "{id} put a borrowed view in the owned inventory"
        );
    }
    let drifted = parse(
        &canonical.replace("byte == 32u8", "byte == 33u8"),
        "drifted.spx",
    )
    .unwrap();
    assert_ne!(format::canonical(&drifted), canonical);
    assert!(graph::verify_json(&drifted, &json).is_err());
}

#[test]
fn byte_and_position_conversion_work_is_constant_and_preserves_results() {
    let steps = |library: &str, expression: &str| {
        let source = format!(
            "{}\n@id(\"app.main\") fn main() -> i64 {{ {expression} }}\n",
            library.replacen("module std.bytes;", "module app;", 1)
        );
        let result = super::interpret_main(&source, "std-byte-conversion");
        let document: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
        assert!(result.returned, "{}", result.envelope);
        (
            document["payload"]["outcome"]["value"]
                .as_str()
                .unwrap()
                .to_owned(),
            document["payload"]["fuel"]["steps_used"].as_u64().unwrap(),
        )
    };
    let (zero, zero_steps) = steps(LIBRARY, "byte_to_i64(0u8)");
    let (max, max_steps) = steps(LIBRARY, "byte_to_i64(255u8)");
    assert_eq!(zero, "0");
    assert_eq!(max, "255");
    assert_eq!(zero_steps, max_steps);
    let (first, first_steps) = steps(LIBRARY, "position_of(1usize)");
    let (large, large_steps) = steps(LIBRARY, "position_of(65537usize)");
    assert_eq!(first, "0");
    assert_eq!(large, "65536");
    assert_eq!(first_steps, large_steps);
    // Independent pre-fix semantics: the old conversion counted each byte unit.
    let legacy = LIBRARY.replace("    i64_from_u8(byte)", "    let mut value = 0;\n    let mut probe = 0u8;\n    while probe != byte { value = value + 1; probe = probe + 1u8; probe != byte }\n    value");
    let (old_result, old_steps) = steps(&legacy, "byte_to_i64(255u8)");
    assert_eq!(old_result, max);
    assert!(
        old_steps > max_steps * 100,
        "old={old_steps}, new={max_steps}"
    );
    // Compare an unchanged representative buffer on the same default budget.
    let comparison = "let data = [255u8; 64]; equals(array_as_slice(data), array_as_slice(data))";
    let expression = format!("if {{ {comparison} }} {{ 1 }} else {{ 0 }}");
    let (old_value, old_compare_steps) = steps(&legacy, &expression);
    let (new_value, new_compare_steps) = steps(LIBRARY, &expression);
    assert_eq!(old_value, new_value);
    assert!(
        old_compare_steps > new_compare_steps * 10,
        "old={old_compare_steps}, new={new_compare_steps}"
    );
    println!("byte 255: {old_steps} -> {max_steps} steps; position 65536: {large_steps} steps; 64-byte comparison: {old_compare_steps} -> {new_compare_steps}");
}

#[test]
fn single_delimiter_steps_match_the_previous_scans_on_the_same_inputs() {
    // Restore both previous bodies from f1da761a0, retaining the actual
    // declaration signatures, stable IDs and contracts in both arms.
    let before = LIBRARY
        .replace(r#"    let length = byte_len(view);
    let index = byte_prefix_class(view, 0usize, length, 0u8, 255u8, needle, needle);
    if index < length { i64_from_usize(index) } else { -1 }"#, r#"    let length = byte_len(view);
    let mut index = 0usize;
    let mut found = -1;
    while index < length && found < 0 {
        found = match byte_get(view, index) { Option::Some { value: byte } => if byte == needle { 0 } else { -1 }, Option::None {} => -1, };
        index = index + 1usize;
        index < length && found < 0
    }
    if found == 0 { position_of(index) } else { -1 }"#)
        .replace(r#"    start + byte_prefix_class(view, start, byte_len(view) - start, 0u8, 255u8, delimiter, delimiter)"#, r#"    let length = byte_len(view);
    let mut index = start;
    let mut scanning = index < length;
    while scanning {
        let found = match byte_get(view, index) { Option::Some { value: matched_value } => matched_value == delimiter, Option::None {} => true, };
        index = if found { index } else { index + 1usize };
        scanning = !found && index < length;
        scanning
    }
    index"#);
    assert_eq!(LIBRARY.matches("byte_prefix_class(").count(), 2);
    assert!(!before.contains("byte_prefix_class("));
    assert!(LIBRARY.len() < before.len());
    println!("OPT3355 library_bytes={}->{}", before.len(), LIBRARY.len());
    for (length, needle, expected) in [(0, 0, -1), (1, 255, 0), (4096, 0, 4095)] {
        let main = format!(
            r#"
@id("app.main")
fn main() -> i64 {{
    let data = [255u8; {length}];
    let view = array_as_slice(data);
    index_of(view, {needle}u8) + i64_from_usize(field_end(view, 0usize, {needle}u8))
}}
"#
        );
        let steps = |library: &str| {
            let program = format!(
                "{}\n{main}",
                library.replacen("module std.bytes;", "module app;", 1)
            );
            let result = super::interpret_main(&program, "delimiter-work");
            assert!(result.returned, "{}", result.envelope);
            let doc: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
            assert_eq!(doc["payload"]["outcome"]["value"], expected.to_string());
            doc["payload"]["fuel"]["steps_used"].as_u64().unwrap()
        };
        let old = steps(&before);
        let new = steps(LIBRARY);
        println!("OPT3355 length={length} needle={needle} steps={old}->{new}");
        if length == 4096 {
            assert!(new < old);
        }
    }
}
