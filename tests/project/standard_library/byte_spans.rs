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
        "std.bytes.equals",
        "std.bytes.starts_with",
        "std.bytes.ends_with",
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
        if matches!(
            id,
            "std.bytes.equals" | "std.bytes.starts_with" | "std.bytes.ends_with"
        ) {
            let serialized = node.to_string();
            assert_eq!(node["params"][1]["ownership_mode"], "borrow", "{id}");
            assert!(!serialized.contains("core.bytes.copy"), "{id}");
            assert!(!serialized.contains("std.bytes.get_or"), "{id}");
            if id == "std.bytes.equals" {
                assert!(serialized.contains("std.bytes.starts_with"));
            } else {
                assert!(serialized.contains("core.bytes.read-le"), "{id}");
            }
        }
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

// Keep the #615 conversion and #3355 delimiter comparisons on the exact
// bytewise callers from 621f0419c, independently of the new word comparison.
fn bytewise_library() -> String {
    let start = LIBRARY.find(r#"@id("std.bytes.equals")"#).unwrap();
    let end = LIBRARY.find(r#"@id("std.bytes.read_u16_le")"#).unwrap();
    let previous = r#"@id("std.bytes.equals")
fn equals(left: borrow Slice<u8>, right: borrow Slice<u8>) -> bool
{
    let length = byte_len(left);
    let mut index = 0usize;
    let mut same = length == byte_len(right);
    while index < length && same {
        same = get_or(left, index, -1) == get_or(right, index, -1);
        index = index + 1usize;
        index < length && same
    }
    same
}

@id("std.bytes.starts_with")
fn starts_with(view: borrow Slice<u8>, prefix: borrow Slice<u8>) -> bool
{
    let length = byte_len(prefix);
    let mut index = 0usize;
    let mut matched = length <= byte_len(view);
    while index < length && matched {
        matched = get_or(view, index, -1) == get_or(prefix, index, -1);
        index = index + 1usize;
        index < length && matched
    }
    matched
}

@id("std.bytes.ends_with")
fn ends_with(view: borrow Slice<u8>, suffix: borrow Slice<u8>) -> bool
{
    let view_length = byte_len(view);
    let suffix_length = byte_len(suffix);
    let mut index = 0usize;
    let mut matched = suffix_length <= view_length;
    let offset = if matched { view_length - suffix_length } else { 0usize };
    while index < suffix_length && matched {
        matched = get_or(view, offset + index, -1) == get_or(suffix, index, -1);
        index = index + 1usize;
        index < suffix_length && matched
    }
    matched
}

"#;
    let mut library = LIBRARY.to_owned();
    library.replace_range(start..end, previous);
    assert_eq!(
        crate::bare_sha256(library.as_bytes()),
        "4c45d8917267a39554f1b426a2d726bf4317e923a6ed5a5330cf09c4fb014060"
    );
    library
}

#[test]
fn byte_and_position_conversion_work_is_constant_and_preserves_results() {
    let bytewise = bytewise_library();
    let library = bytewise.as_str();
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
    let (zero, zero_steps) = steps(library, "byte_to_i64(0u8)");
    let (max, max_steps) = steps(library, "byte_to_i64(255u8)");
    assert_eq!(zero, "0");
    assert_eq!(max, "255");
    assert_eq!(zero_steps, max_steps);
    let (first, first_steps) = steps(library, "position_of(1usize)");
    let (large, large_steps) = steps(library, "position_of(65537usize)");
    assert_eq!(first, "0");
    assert_eq!(large, "65536");
    assert_eq!(first_steps, large_steps);
    // Independent pre-fix semantics: the old conversion counted each byte unit.
    let legacy = library.replace("    i64_from_u8(byte)", "    let mut value = 0;\n    let mut probe = 0u8;\n    while probe != byte { value = value + 1; probe = probe + 1u8; probe != byte }\n    value");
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
    let (new_value, new_compare_steps) = steps(library, &expression);
    assert_eq!(old_value, new_value);
    assert!(
        old_compare_steps > new_compare_steps * 10,
        "old={old_compare_steps}, new={new_compare_steps}"
    );
    println!("byte 255: {old_steps} -> {max_steps} steps; position 65536: {large_steps} steps; 64-byte comparison: {old_compare_steps} -> {new_compare_steps}");
}

#[test]
fn single_delimiter_steps_match_the_previous_scans_on_the_same_inputs() {
    let bytewise = bytewise_library();
    let library = bytewise.as_str();
    // Restore both previous bodies from f1da761a0, retaining the actual
    // declaration signatures, stable IDs and contracts in both arms.
    let before = library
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
    assert_eq!(library.matches("byte_prefix_class(").count(), 2);
    assert!(!before.contains("byte_prefix_class("));
    assert!(library.len() < before.len());
    println!("OPT3355 library_bytes={}->{}", before.len(), library.len());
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
        let new = steps(library);
        println!("OPT3355 length={length} needle={needle} steps={old}->{new}");
        if length == 4096 {
            assert!(new < old);
        }
    }
}

#[test]
fn byte_comparison_steps_and_selected_native_reads() {
    // All three public comparisons use the same pair. Each call must stop
    // after its first unequal byte (old) or first unequal chunk (new).
    let previous = bytewise_library();
    println!(
        "OPT3356 library_bytes={}->{}",
        previous.len(),
        LIBRARY.len()
    );
    let mut cases = String::new();
    let mut calls = Vec::new();
    let mut scalar = String::new();
    let mut words = String::new();
    let mut fast_words = String::new();
    for (number, (len, mismatch)) in [
        (0usize, None),
        (1, None),
        (2, None),
        (4, None),
        (8, None),
        (17, Some(8)),
        (17, Some(16)),
        (1024, Some(0)),
        (1024, None),
    ]
    .into_iter()
    .enumerate()
    {
        let right = match mismatch {
            Some(0) => format!("[0u8; {len}]"),
            Some(at) => {
                let mut values = vec!["255u8"; len];
                values[at] = "0u8";
                format!("[{}]", values.join(", "))
            }
            None => format!("[255u8; {len}]"),
        };
        let expected = mismatch.is_none();
        let body = format!(
            r#"
    let left = [255u8; {len}];
    let right = {right};
    let a = array_as_slice(left);
    let b = array_as_slice(right);
    let equal = equals(a, b);
    let prefix = starts_with(a, b);
    let suffix = ends_with(a, b);
    if equal == {expected} && prefix == {expected} && suffix == {expected} {{ 0 }} else {{ 1 }}
"#
        );
        let steps = |library: &str| {
            let program = format!(
                "{}\n@id(\"app.main\") fn main() -> i64 {{{body}}}\n",
                library.replacen("module std.bytes;", "module app;", 1)
            );
            let result = super::interpret_main(&program, "byte-comparison");
            assert!(result.returned, "{}", result.envelope);
            let doc: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
            assert_eq!(doc["payload"]["outcome"]["value"], "0");
            doc["payload"]["fuel"]["steps_used"].as_u64().unwrap()
        };
        let old = steps(&previous);
        let new = steps(LIBRARY);
        if len == 1024 && expected {
            assert!(new < old);
        }
        let compared = mismatch.map_or(len, |at| at + 1);
        let chunks = compared.div_ceil(8);
        let bytes = len.min(chunks * 8);
        println!("OPT3356 length={len} mismatch={mismatch:?} steps={old}->{new} expected_native_gets={} expected_word_reads={} expected_word_bytes={}", 6*compared, 6*chunks, 6*bytes);
        scalar.push_str(&"G".repeat(6 * compared));
        for _ in 0..3 {
            for start in (0..compared).step_by(8) {
                let word = format!("W{}", "B".repeat((len - start).min(8)));
                words.push_str(&word.repeat(2));
                let width = (len - start).min(8);
                let fast = match width {
                    2 | 4 | 8 => format!("W{width}"),
                    _ => format!("W{}", "B".repeat(width)),
                };
                fast_words.push_str(&fast.repeat(2));
            }
        }
        cases.push_str(&format!(
            "@id(\"app.pair{number}\") fn pair{number}() -> i64 {{{body}}}\n"
        ));
        calls.push(format!("pair{number}()"));
    }
    let root = crate::temp_dir::TempDir::new("comparison-reads");
    for (label, library, expected) in [
        ("before", previous.as_str(), scalar),
        ("after", LIBRARY, words),
    ] {
        let program = format!(
            "{}\n{cases}@id(\"app.main\") fn main() -> i64 {{ {} }}\n",
            library.replacen("module std.bytes;", "module app;", 1),
            calls.join(" + ")
        );
        let ast = parse(&program, "comparison.spx").unwrap();
        let generated = semaprax::codegen::emit_c(&ast).unwrap();
        // The wrapper records only calls actually made at a selected fixed-size
        // word load. Scalar fallback continues to report its real byte reads.
        let mut probe = String::from(concat!(
            "#include <stdio.h>\n#include <string.h>\n",
            "void *spx_test_word_memcpy(void *dst, const void *src, size_t n) { ",
            "fputc(n == 2 ? '2' : n == 4 ? '4' : n == 8 ? '8' : '?', stderr); ",
            "return memcpy(dst, src, n); }\n",
        ));
        assert_eq!(generated.matches("int main(void) {").count(), 1);
        for line in generated.lines() {
            if line.contains(".spx_payload.") && line.contains(").ptr[") {
                probe.push_str("fputc('G', stderr); ");
            } else if line.contains("uint64_t spx_word_read_value =") {
                probe.push_str("fputc('W', stderr); ");
            } else if line.contains("spx_word_read_value |=") {
                probe.push_str("fputc('B', stderr); ");
            }
            if line.contains("memcpy(&spx_word_read_value,") {
                probe.push_str(&line.replace("memcpy(", "spx_test_word_memcpy("));
            } else {
                probe.push_str(line);
            }
            probe.push('\n');
            if line.trim() == "int main(void) {" {
                probe.push_str(concat!(
                    "#if defined(__STDC_HOSTED__) && __STDC_HOSTED__ == 1 && ",
                    "defined(__BYTE_ORDER__) && defined(__ORDER_LITTLE_ENDIAN__) && ",
                    "__BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__ && ",
                    "defined(SIZE_MAX) && SIZE_MAX >= UINT64_MAX && ",
                    "defined(UINT16_MAX) && defined(UINT32_MAX)\n",
                    "fputc('L', stderr);\n#else\nfputc('S', stderr);\n#endif\n",
                ));
            }
        }
        for level in ["-O0", "-O2"] {
            let binary = root.join(format!("{label}{level}{}", std::env::consts::EXE_SUFFIX));
            super::compile_c(&probe, &binary, level);
            let output = std::process::Command::new(binary).output().unwrap();
            assert!(output.status.success(), "{label} {level}: {output:?}");
            assert_eq!(output.stdout, b"0\n");
            let trace = String::from_utf8(output.stderr).unwrap();
            let (target, trace) = trace.split_at(1);
            let count = |event: char| trace.matches(event).count();
            println!(
                "OPT3356 {label} {level} native_gets={} word_reads={} word_bytes={} fixed_loads={}",
                count('G'),
                count('W'),
                count('B') + 2 * count('2') + 4 * count('4') + 8 * count('8'),
                count('2') + count('4') + count('8')
            );
            let wanted = if label == "after" && target == "L" {
                &fast_words
            } else {
                &expected
            };
            assert!(target == "L" || target == "S");
            assert_eq!(trace, wanted, "{label} {level} target={target}");
        }
    }
}

#[test]
fn native_bounded_remainder_preserves_checked_addition() {
    let source = r#"module checksum;
@id("checksum.reduce")
fn reduce(acc: usize, word: usize, divisor: usize) -> usize {
    (acc + (word % 7usize)) % 11usize
}
@id("app.main")
fn main() -> i64 {
    if reduce(0usize, 0usize, 7usize) == 0usize &&
       reduce(4usize, 13usize, 7usize) == 10usize &&
       reduce(5usize, 13usize, 7usize) == 0usize &&
       reduce(15usize, 13usize, 7usize) == 10usize &&
       reduce(16usize, 13usize, 7usize) == 0usize &&
       reduce(21usize, 13usize, 7usize) == 5usize &&
       reduce(18446744073709551600usize, 13usize, 7usize) == 6usize { 0 } else { 1 }
}
"#;
    let emit =
        |text: &str| semaprax::codegen::emit_c(&parse(text, "checksum.spx").unwrap()).unwrap();
    let generated = emit(source);
    assert!(generated.contains("spx_bounded_remainder"));
    let root = crate::temp_dir::TempDir::new("bounded-remainder");
    for level in ["-O0", "-O2"] {
        let binary = root.join(format!("checksum{level}{}", std::env::consts::EXE_SUFFIX));
        super::compile_c(&generated, &binary, level);
        super::run_returns_zero(&binary);
    }

    let overflow = source.replace(
        "reduce(0usize, 0usize,",
        "reduce(18446744073709551615usize, 1usize,",
    );
    assert_ne!(overflow, source);
    let overflow_c = emit(&overflow);
    assert!(overflow_c.contains("spx_bounded_remainder"));
    let binary = root.join(format!("overflow{}", std::env::consts::EXE_SUFFIX));
    super::compile_c(&overflow_c, &binary, "-O2");
    let output = std::process::Command::new(binary).output().unwrap();
    assert_eq!(output.status.code(), Some(71));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("addition overflow"));

    for expression in [
        "(acc + (word % 0usize)) % 11usize",  // inner failure
        "(acc + (word % 7usize)) % 0usize",   // outer failure
        "(acc + (word % 7usize)) % 8usize",   // power of two
        "(acc + (word % 12usize)) % 11usize", // inner bound exceeds outer
        "(acc + (word % divisor)) % 11usize", // dynamic inner divisor
        "(acc + (word % 7usize)) % divisor",  // dynamic outer divisor
        "(acc + (word % 7usize)) % 18446744073709551615usize", // too wide
    ] {
        let changed = source.replace("(acc + (word % 7usize)) % 11usize", expression);
        assert_ne!(changed, source);
        assert!(
            !emit(&changed).contains("spx_bounded_remainder"),
            "{expression}"
        );
    }
}
