//! Declared-input tests whose programs hold collections: every engine gives the
//! same report (docs/PROJECT-TEST-CASES-V1.md).
use super::declared_inputs::on_all;
use super::*;

/// Lists beside texts, written files and output, and at their length limit.
/// Calls nest at most 256 deep, so a long list grows by rows of 128.
const LISTS: &str = r#"module app.lists;

permit { fs.read, fs.write, process.stdout.write }

@id("app.main") fn main() -> i64 { 0 }

@id("app.row")
fn row(size: i64, items: List<i64>) -> List<i64>
{
    if size == 0 { items } else { row(size - 1, list_cons(size, items)) }
}

@id("app.rows")
fn rows(count: i64, items: List<i64>) -> List<i64>
{
    if count == 0 { items } else { rows(count - 1, row(128, items)) }
}

@id("app.sum")
fn sum(items: List<i64>) -> i64
{
    match list_uncons(items) {
        ListStep::Nil {} => 0,
        ListStep::Cons { head, tail } => head + sum(tail),
    }
}

@id("app.first")
fn first(items: List<i64>) -> i64
{
    match list_uncons(items) {
        ListStep::Nil {} => -1,
        ListStep::Cons { head, tail } => head,
    }
}

@id("app.test_shared_tail")
fn test_shared_tail() -> i64
{
    let tail = row(3, list_nil());
    let left = list_cons(10, tail);
    let right = list_cons(20, tail);
    if sum(left) == 16 && sum(right) == 26 && sum(tail) == 6 && first(list_nil()) == -1 { 0 } else { 1 }
}

@id("app.test_beside_files")
@given_file("in", "text")
@expect_file("out", "text")
@expect_stdout("text")
fn test_beside_files() -> i64
    uses { fs.read, fs.write, process.stdout.write }
{
    let before = rows(40, list_nil());
    let from = "in";
    let text = file_read_text(string_as_str(from));
    let bytes = str_as_bytes(string_as_str(text));
    let to = "out";
    let after = rows(40, list_nil());
    let written = file_write_new(str_as_bytes(string_as_str(to)), 3usize, bytes, byte_len(bytes));
    let shown = stdout_write(bytes);
    let last = rows(64, list_nil());
    if written == 4usize && shown == 4usize && first(before) == 1 && first(after) == 1 && first(last) == 1 { 0 } else { 1 }
}

@id("app.test_over_the_limit")
fn test_over_the_limit() -> i64
{
    first(list_cons(7, rows(64, list_nil())))
}

@id("app.test_deep")
fn test_deep() -> i64
{
    sum(rows(3, list_nil()))
}
"#;

#[test]
fn declared_lists_give_equal_results_on_every_engine() {
    let fixture = temp_dir::TempDir::new_canonical("declared-lists");
    let report = on_all(&fixture, LISTS);
    assert_eq!(
        failures(&report),
        [
            "",
            "",
            "failed with `semaprax.runtime.v1` status 2",
            "exceeded the call-depth bound"
        ],
        "{report}"
    );
}

/// Vectors of every number type and of a record, without a byte or text value,
/// and more live vectors than the 64 that native code once allowed.
const NUMBERS: &str = r#"module app.numbers;

@id("app.main") fn main() -> i64 { 0 }

@id("app.point")
record Point
{
    @id("app.point.x")
    x: i64,
    @id("app.point.weight")
    weight: f64,
    @id("app.point.shown")
    shown: bool,
}

@id("app.total")
fn total(items: borrow Vec<i64>) -> i64
{
    let mut sum = 0;
    for i in 0usize..vec_len<i64>(items) {
        sum = sum * 10 + vec_get<i64>(items, i);
        0
    }
    sum
}

@id("app.numbers")
fn numbers() -> Vec<i64>
{
    let mut items = vec_with_capacity<i64>(4usize);
    items = vec_push<i64>(items, 3);
    items = vec_push<i64>(items, -1);
    items = vec_push<i64>(items, 2);
    items
}

@id("app.hold")
fn hold(more: i64) -> i64
{
    let mut items = vec_with_capacity<i64>(1usize);
    items = vec_push<i64>(items, more);
    let below = if more == 0 { 0 } else { hold(more - 1) };
    below + vec_get<i64>(items, 0usize) - more
}

@id("app.test_operations")
fn test_operations() -> i64
{
    let mut items = numbers();
    let first = total(items) == 292;
    items = vec_set<i64>(items, 1usize, 7);
    items = vec_reserve_exact<i64>(items, 5usize);
    let grown = vec_capacity<i64>(items) == 8usize && total(items) == 372;
    items = vec_sort<i64>(items);
    let sorted = total(items) == 237;
    items = vec_clear<i64>(items);
    if first && grown && sorted && vec_len<i64>(items) == 0usize { 0 } else { 1 }
}

@id("app.test_types")
fn test_types() -> i64
{
    let small = vec_of<u8>(255u8, 1u8);
    let signed = vec_of<i32>(-5i32, 6i32);
    let size = vec_of<usize>(18446744073709551615usize);
    let half = vec_of<f32>(-0.5f32);
    let third = vec_sort<f64>(vec_of<f64>(1.5, -0.25));
    let flag = vec_of<bool>(true, false);
    let sign = vec_of<char>('é', '𝄞');
    let whole = vec_get<u8>(small, 0usize) == 255u8 && vec_get<i32>(signed, 0usize) == -5i32 && vec_get<usize>(size, 0usize) == 18446744073709551615usize;
    let real = vec_get<f32>(half, 0usize) == -0.5f32 && vec_get<f64>(third, 0usize) == -0.25;
    if whole && real && vec_get<bool>(flag, 0usize) && vec_get<char>(sign, 1usize) == '𝄞' { 0 } else { 1 }
}

@id("app.test_records")
fn test_records() -> i64
{
    let mut points = vec_with_capacity<Point>(2usize);
    points = vec_push<Point>(points, Point { x: 5, weight: 0.5, shown: true });
    points = vec_push<Point>(points, Point { x: 4, weight: 2.0, shown: false });
    points = vec_sort<Point>(points);
    let first = vec_get<Point>(points, 0usize);
    let second = vec_get<Point>(points, 1usize);
    if first.x == 4 && first.weight == 2.0 && second.shown && vec_len<Point>(points) == 2usize { 0 } else { 1 }
}

@id("app.test_iterates")
fn test_iterates() -> i64
{
    let mut sum = 0;
    let items = numbers();
    for item in items {
        sum = sum + item;
        0
    }
    sum - 4
}

@id("app.test_drops")
fn test_drops() -> i64
{
    let mut sum = 0;
    for round in 0usize..200usize {
        let items = numbers();
        sum = sum + total(items) - 292;
        0
    }
    sum
}

@id("app.test_64_live") fn test_64_live() -> i64 { hold(63) }

@id("app.test_200_live") fn test_200_live() -> i64 { hold(199) }

@id("app.test_full")
fn test_full() -> i64
{
    let items = vec_push<i64>(vec_with_capacity<i64>(0usize), 1);
    vec_get<i64>(items, 0usize)
}

@id("app.test_index")
fn test_index() -> i64
{
    let items = numbers();
    vec_get<i64>(items, 3usize)
}

@id("app.test_capacity")
fn test_capacity() -> i64
{
    let half = vec_with_capacity<i64>(4096usize);
    let items = vec_with_capacity<i64>(vec_capacity<i64>(half) * 2usize + 1usize);
    if vec_len<i64>(items) == 0usize { 0 } else { 1 }
}
"#;

/// Every kind of import and local function in one module.
const MIXED: &str = r#"module app.mixed;

permit { fs.read, fs.write, process.args.read, process.stdout.write }

@id("app.main") fn main() -> i64 { 0 }

@id("app.first")
fn first(items: List<i64>) -> i64
{
    match list_uncons(items) {
        ListStep::Nil {} => -1,
        ListStep::Cons { head, tail } => head,
    }
}

@id("app.sizes")
fn sizes(text: borrow Slice<u8>) -> Vec<usize>
{
    let mut items = vec_with_capacity<usize>(2usize);
    items = vec_push<usize>(items, 7usize);
    items = vec_push<usize>(items, byte_len(text));
    items
}

@id("app.test_mixed")
@given_file("in", "text")
@given_args("a", "b")
@expect_file("out", "text")
@expect_stdout("size+4")
fn test_mixed() -> i64
    uses { fs.read, fs.write, process.args.read, process.stdout.write }
{
    let items = list_cons(9, list_nil());
    let from = "in";
    let text = file_read_text(string_as_str(from));
    let found = sizes(str_as_bytes(string_as_str(text)));
    let size = vec_get<usize>(found, 1usize);
    let mut counts = map_new<string, i64>(4usize);
    let key = "k";
    counts = map_insert(counts, key, first(items));
    let label = "size";
    let shown = string_format("{}+{}", label, size);
    let to = "out";
    let bytes = str_as_bytes(string_as_str(text));
    let written = file_write_new(str_as_bytes(string_as_str(to)), 3usize, bytes, byte_len(bytes));
    let sent = stdout_write(str_as_bytes(string_as_str(shown)));
    let buffer = bytes_set(bytes_zeroed(2usize), 1usize, 5u8);
    let view = bytes_as_slice(buffer);
    let owned = match byte_get(view, 1usize) {
        Option::Some { value } => value == 5u8,
        Option::None {} => false,
    };
    let other = "k";
    if written == size && sent == 6usize && args_len() == 2usize && owned && map_get_or(counts, other, 0) == 9 { 0 } else { 1 }
}
"#;

fn failures(report: &serde_json::Value) -> Vec<&str> {
    let rows = report["tests"].as_array().unwrap().iter();
    rows.map(|row| row["failure"].as_str().unwrap_or_default())
        .collect()
}

#[test]
fn declared_vectors_give_equal_results_on_every_engine() {
    let fixture = temp_dir::TempDir::new_canonical("declared-vectors");
    let report = on_all(&fixture, NUMBERS);
    let status = |code| format!("failed with `semaprax.vec.v1` status {code}");
    let mut expected = vec![String::new(); 7];
    expected.extend([status(1), status(2), status(3)]);
    assert_eq!(failures(&report), expected, "{report}");
    let report = on_all(&fixture, MIXED);
    assert_eq!(failures(&report), [""], "{report}");
}
