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
    let failures: Vec<_> = report["tests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["failure"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        failures,
        [
            "",
            "",
            "failed with `semaprax.runtime.v1` status 2",
            "exceeded the call-depth bound"
        ],
        "{report}"
    );
}
