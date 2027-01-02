//! Borrowed task readers agree across the interpreter, native and Web backends.
use semaprax::{codegen, parse};

const SOURCE: &str = include_str!("../../../examples/task-captures.spx");
const DISPATCH: &str = "spx_status = spx_task_dispatch(";

fn dispatch_count(source: &str) -> usize {
    let program = parse(source, "task-reader.spx").unwrap();
    codegen::emit_c(&program).unwrap().matches(DISPATCH).count()
}

fn reader_result(source: &str) -> String {
    let result = source.replace("if total == 42 && count == 42 { 42 } else { 0 }", "total");
    assert_ne!(result, source);
    result
}

#[test]
fn borrowed_readers_match_for_empty_and_uneven_halves() {
    assert_eq!(dispatch_count(SOURCE), 1);
    super::default_prints(SOURCE, 42, "");

    let source = reader_result(SOURCE);
    for middle in ["0usize", "length"] {
        let empty = source.replace("length / 2usize", middle);
        assert_ne!(empty, source);
        assert_eq!(dispatch_count(&empty), 1);
        super::default_prints(&empty, 42, "");
    }
    let uneven = source.replace("[10u8, 11u8, 10u8, 11u8]", "[10u8, 11u8, 10u8, 11u8, 7u8]");
    assert_ne!(uneven, source);
    assert_eq!(dispatch_count(&uneven), 1);
    super::default_prints(&uneven, 49, "");
}

#[test]
fn reader_failure_is_sticky_across_backends() {
    let source = SOURCE
        .replace("total = total + value", "total = total / value")
        .replace("[10u8, 11u8, 10u8, 11u8]", "[0u8, 11u8, 10u8, 11u8]");
    assert_ne!(source, SOURCE);
    assert_eq!(dispatch_count(&source), 1);
    super::default_fails(&source, super::ARITHMETIC, "semaprax.arithmetic.v1 4");
}

#[test]
fn nonstandard_stride_remains_serial_and_keeps_its_result() {
    let source = reader_result(SOURCE).replace("index = index + 1usize", "index = index + 2usize");
    assert!(!source.contains("index = index + 1usize"));
    assert_eq!(dispatch_count(&source), 0);
    super::default_prints(&source, 20, "");
}

#[cfg(unix)]
#[test]
fn oversized_internal_view_stays_on_caller() {
    if !super::command_available("clang") {
        return;
    }
    let (prefix, _) = SOURCE.split_once("@id(\"task_captures.main\")").unwrap();
    let mut source = prefix.replace("length / 2usize", "0usize");
    source.push_str(
        r#"@id("task_captures.main")
fn main() -> i64 {
    let buffer = bytes_zeroed(65537usize);
    let view = bytes_as_slice(buffer);
    split_sum(view)
}
"#,
    );
    let c = codegen::emit_c(&parse(&source, "oversize.spx").unwrap()).unwrap();
    assert_eq!(c.matches(DISPATCH).count(), 1);
    assert!(c.contains("spx_status = spx_task_serial("));
    let c = c.replace(DISPATCH, "abort(); spx_status = spx_task_dispatch(");
    let fixture = super::Fixture::new(&source);
    let exe = fixture.root.join("oversize-reader");
    codegen::compile_native_executable(&c, &exe).unwrap();
    let output = std::process::Command::new(&exe).output().unwrap();
    std::fs::remove_file(exe).unwrap();
    fixture.cleanup();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"0\n");
}

// Two independent readers can finish before a later task takes an unrelated
// owner. The owning call remains in the same scope and the scalar result uses
// every row, so parity covers the prefix and its continuation together.
fn readers_then_owner(reverse: bool, failing_reader: bool, failing_owner: bool) -> String {
    let (sum, _) = SOURCE.split_once("@id(\"task_captures.add\")").unwrap();
    let second = sum
        .split_once('@')
        .unwrap()
        .1
        .replace("task_captures.sum", "task_captures.sum_second")
        .replace("fn sum(", "fn sum_second(");
    let second = if failing_reader {
        second.replace("total = total + value", "total = total / value")
    } else {
        second
    };
    let (first_row, second_row) = if reverse {
        (
            "let b = sum_second(second_view);",
            "let a = sum(first_view);",
        )
    } else {
        (
            "let a = sum(first_view);",
            "let b = sum_second(second_view);",
        )
    };
    let size_result = if failing_owner {
        "1 / i64_from_usize(byte_len(view))"
    } else {
        "i64_from_usize(byte_len(view))"
    };
    let owner_length = if failing_owner { 0 } else { 7 };
    format!(
        r#"{sum}
@{second}
@id("task_captures.size_after_readers")
fn size_after_readers(input: own Bytes) -> i64 {{
    let view = bytes_as_slice(input);
    {size_result}
}}
@id("task_captures.combine_three")
fn combine_three(a: i64, b: i64, c: i64) -> i64 {{ a + b + c }}
@id("task_captures.main")
fn main() -> i64 {{
    let first_data = [2u8, 3u8];
    let second_data = [0u8, 11u8, 19u8];
    let first = bytes_copy(array_as_slice(first_data));
    let second = bytes_copy(array_as_slice(second_data));
    let owner = bytes_zeroed({owner_length}usize);
    let first_view = bytes_as_slice(first);
    let second_view = bytes_as_slice(second);
    tasks {{
        {first_row}
        {second_row}
        let c = size_after_readers(owner);
        let result = combine_three(a, b, c);
        join result
    }}
}}
"#
    )
}

#[test]
fn reader_prefix_then_owning_call_matches_all_backends() {
    for reverse in [false, true] {
        let source = readers_then_owner(reverse, false, false);
        assert_eq!(dispatch_count(&source), 1);
        super::default_prints(&source, 42, "");
    }
}

#[test]
fn reader_failure_before_owning_call_matches_all_backends() {
    for reverse in [false, true] {
        let source = readers_then_owner(reverse, true, false);
        assert_eq!(dispatch_count(&source), 1);
        super::default_fails(&source, super::ARITHMETIC, "semaprax.arithmetic.v1 4");
    }
}

#[test]
fn owning_callee_failure_after_reader_join_matches_all_backends() {
    for reverse in [false, true] {
        let source = readers_then_owner(reverse, false, true);
        assert_eq!(dispatch_count(&source), 1);
        super::default_fails(&source, super::ARITHMETIC, "semaprax.arithmetic.v1 4");
    }
}
