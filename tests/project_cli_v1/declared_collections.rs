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
/// and 200 that live at once: no engine limits their number.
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

@id("app.test_above_old_capacity")
fn test_above_old_capacity() -> i64
{
    let items = vec_with_capacity<i64>(8193usize);
    if vec_capacity<i64>(items) == 8193usize { 0 } else { 1 }
}

@id("app.test_capacity")
fn test_capacity() -> i64
{
    let base = vec_with_capacity<i64>(4096usize);
    let items = vec_with_capacity<i64>(vec_capacity<i64>(base) * 4096usize + 1usize);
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

/// `Box`, vectors of `Bytes` and of records with two of them, their iterators,
/// and the 4,096 boxes that may live at once.
const OWNED: &str = r#"module app.owned;

@id("app.main") fn main() -> i64 { 0 }

@id("app.pair")
record Pair
{
    @id("app.pair.left")
    left: Bytes,
    @id("app.pair.size")
    size: i32,
    @id("app.pair.right")
    right: Bytes,
}

@id("app.blobs")
fn blobs() -> Vec<Bytes>
{
    let mut items = vec_with_capacity<Bytes>(3usize);
    items = vec_push<Bytes>(items, bytes_zeroed(1usize));
    items = vec_push<Bytes>(items, bytes_set(bytes_zeroed(2usize), 1usize, 4u8));
    items = vec_push<Bytes>(items, bytes_zeroed(3usize));
    items
}

@id("app.pairs")
fn pairs() -> Vec<Pair>
{
    let mut items = vec_with_capacity<Pair>(2usize);
    items = vec_push<Pair>(items, Pair { left: bytes_zeroed(1usize), size: -7i32, right: bytes_zeroed(2usize) });
    items = vec_push<Pair>(items, Pair { left: bytes_zeroed(3usize), size: 9i32, right: bytes_zeroed(1usize) });
    items
}

@id("app.size")
fn size(data: own Bytes) -> usize
{
    byte_len(bytes_as_slice(data))
}

@id("app.hold")
fn hold(more: i64) -> i64
{
    let b0 = box_new<i64>(more);
    let b1 = box_new<i64>(more);
    let b2 = box_new<i64>(more);
    let b3 = box_new<i64>(more);
    let b4 = box_new<i64>(more);
    let b5 = box_new<i64>(more);
    let b6 = box_new<i64>(more);
    let b7 = box_new<i64>(more);
    let b8 = box_new<i64>(more);
    let b9 = box_new<i64>(more);
    let b10 = box_new<i64>(more);
    let b11 = box_new<i64>(more);
    let b12 = box_new<i64>(more);
    let b13 = box_new<i64>(more);
    let b14 = box_new<i64>(more);
    let b15 = box_new<i64>(more);
    let b16 = box_new<i64>(more);
    let b17 = box_new<i64>(more);
    let b18 = box_new<i64>(more);
    let b19 = box_new<i64>(more);
    let below = if more == 0 { 0 } else { hold(more - 1) };
    below + box_get<i64>(b0) + box_get<i64>(b19) - 2 * more
}

@id("app.test_boxes")
fn test_boxes() -> i64
{
    let small = box_new<u8>(255u8);
    let signed = box_new<i32>(-5i32);
    let real = box_new<f64>(-0.25);
    let sign = box_new<char>('𝄞');
    let owned = box_new<Bytes>(bytes_set(bytes_zeroed(2usize), 1usize, 9u8));
    let unused = box_new<Bytes>(bytes_zeroed(1usize));
    let read = box_get<u8>(small) == 255u8 && box_get<f64>(real) == -0.25 && box_get<char>(sign) == '𝄞';
    if read && box_into_inner<i32>(signed) == -5i32 && size(box_into_inner<Bytes>(owned)) == 2usize { 0 } else { 1 }
}

@id("app.test_blobs")
fn test_blobs() -> i64
{
    let mut sum = 0usize;
    let items = blobs();
    for own item in vec_into_iter<Bytes>(items) {
        sum = sum * 10usize + byte_len(bytes_as_slice(item));
        0
    }
    let mut seen = 0;
    let others = vec_reserve_exact<Bytes>(vec_set<Bytes>(blobs(), 0usize, bytes_zeroed(7usize)), 4usize);
    let room = vec_capacity<Bytes>(others);
    for own item in vec_into_iter<Bytes>(others) {
        seen = seen + 1;
        if byte_len(bytes_as_slice(item)) == 2usize { break; }
        0
    }
    let empty = vec_clear<Bytes>(blobs());
    if sum == 123usize && seen == 2 && room == 7usize && vec_len<Bytes>(empty) == 0usize { 0 } else { 1 }
}

@id("app.test_pairs")
fn test_pairs() -> i64
{
    let mut sum = 0i32;
    let items = pairs();
    let count = vec_len<Pair>(items);
    for own item in vec_into_iter<Pair>(items) {
        sum = sum * 10i32 + item.size;
        0
    }
    let empty = vec_clear<Pair>(pairs());
    if sum == -61i32 && count == 2usize && vec_capacity<Pair>(empty) == 2usize { 0 } else { 1 }
}

@id("app.test_4000_boxes") fn test_4000_boxes() -> i64 { hold(199) }

@id("app.test_5000_boxes") fn test_5000_boxes() -> i64 { hold(249) }

@id("app.test_full")
fn test_full() -> i64
{
    let mut items = vec_with_capacity<Bytes>(1usize);
    items = vec_push<Bytes>(items, bytes_zeroed(1usize));
    items = vec_push<Bytes>(items, bytes_zeroed(1usize));
    0
}

@id("app.test_pair_capacity")
fn test_pair_capacity() -> i64
{
    let items = vec_with_capacity<Pair>(4097usize);
    0
}
"#;

/// Vectors of records with a text, of texts and of vectors.
const LEAVES: &str = r#"module app.leaves;

@id("app.main") fn main() -> i64 { 0 }

@id("app.entry")
record Entry
{
    @id("app.entry.key")
    key: i64,
    @id("app.entry.text")
    text: string,
}

@id("app.entries")
fn entries() -> Vec<Entry>
{
    let mut rows = vec_with_capacity<Entry>(3usize);
    rows = vec_push<Entry>(rows, Entry { key: 2, text: "b" });
    rows = vec_push<Entry>(rows, Entry { key: 1, text: "é" });
    rows = vec_push<Entry>(rows, Entry { key: 2, text: "a" });
    rows
}

@id("app.test_entries")
fn test_entries() -> i64
{
    let mut rows = entries();
    let unique = vec_unique_by<Entry>(rows, "text") && !vec_unique_by<Entry>(rows, "key");
    rows = vec_sort_by<Entry>(rows, "key:desc,text:asc");
    let sorted = vec_field<Entry>(rows, 0usize, "text") == str"a" && vec_field<Entry>(rows, 2usize, "key") == 1;
    rows = vec_update_field<Entry>(rows, 1usize, 7, "key");
    let copy = vec_clone_at<Entry>(rows, 1usize);
    rows = vec_replace<Entry>(rows, 0usize, Entry { key: 9, text: "new" });
    let mut keys = 0;
    let mut length = 0;
    for own row in vec_into_iter<Entry>(rows) {
        keys = keys * 10 + row.key;
        length = length + string_len(row.text);
        0
    }
    if unique && sorted && copy.key == 7 && keys == 971 && length == 6 { 0 } else { 1 }
}

@id("app.test_texts")
fn test_texts() -> i64
{
    let mut words = vec_with_capacity<string>(2usize);
    words = vec_push<string>(words, "b");
    words = vec_push<string>(words, "a");
    words = vec_sort_owned<string>(words);
    let first = vec_clone_at<string>(words, 0usize);
    if first == "a" { 0 } else { 1 }
}

@id("app.test_rows")
fn test_rows() -> i64
{
    let mut grid = vec_with_capacity<Vec<i64>>(2usize);
    grid = vec_push<Vec<i64>>(grid, vec_of<i64>(1, 2));
    grid = vec_push<Vec<i64>>(grid, vec_of<i64>(3));
    let read = vec_cell<Vec<i64>>(grid, 0usize, 1usize) == 2 && vec_row_len<Vec<i64>>(grid, 1usize) == 1usize;
    let mut cells = 0usize;
    for own row in vec_into_iter<Vec<i64>>(grid) {
        cells = cells + vec_len<i64>(row);
        0
    }
    if read && cells == 3usize { 0 } else { 1 }
}

@id("app.test_index")
fn test_index() -> i64
{
    let rows = entries();
    let row = vec_clone_at<Entry>(rows, 3usize);
    row.key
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
    let mut expected = vec![String::new(); 6];
    expected.extend([status(1), status(2), String::new(), status(3)]);
    assert_eq!(failures(&report), expected, "{report}");
    let report = on_all(&fixture, MIXED);
    assert_eq!(failures(&report), [""], "{report}");
}

#[test]
fn declared_owned_collections_give_equal_results_on_every_engine() {
    let fixture = temp_dir::TempDir::new_canonical("declared-owned");
    let report = on_all(&fixture, OWNED);
    assert_eq!(
        failures(&report),
        [
            "",
            "",
            "",
            "",
            "failed with `semaprax.box.v1` status 1",
            "failed with `semaprax.vec.v1` status 1",
            "failed with `semaprax.vec.v1` status 3",
        ],
        "{report}"
    );
    let report = on_all(&fixture, LEAVES);
    assert_eq!(
        failures(&report),
        ["", "", "", "failed with `semaprax.vec.v1` status 2"],
        "{report}"
    );
}
