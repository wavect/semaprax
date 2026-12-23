//! Vector updates on one path beside text that a condition read (#2954).
use super::owned_text_loop_exits::{
    assert_interpreter, assert_native_settlement, assert_roundtrip,
};

const SOURCE: &str = r#"module test.owned_text_branch_updates;

@id("branch.updates")
fn updates(w: string, n: i64) -> i64
{
    let mut v: Vec<i64> = [1, 2];
    if w == "ab" { v[0] = 7; }
    if string_len(w) > 1 && n > 0 { let next = v[1] + 1; v[1] = next; }
    if n > 9 { v[0] = 1; } else if w != "zz" { let next = v[1] * 3; v[1] = next; }
    if n > 0 { if w == "no" { v[0] = 0; } }
    let kind = match string_len(w) { 2 => 1, _ => 0, };
    if kind == 1 { let next = v[0] + string_len(w); v[0] = next; }
    let shown = string_len("n" + string_from_i64(n));
    if shown > 1 { let last = v[1]; v = vec_set<i64>(v, 1usize, last + string_len("n" + string_from_i64(n))); }
    if w == "zz" { return -1; }
    let mut total = 0;
    for x in v { total = total * 10 + x; }
    total
}

@id("branch.taken")
fn taken() -> i64 { updates("ab", 1) }

@id("branch.skipped")
fn skipped() -> i64 { updates("c", 0) }

@id("branch.returned")
fn returned() -> i64 { updates("zz", 0) }

@id("branch.failure")
fn failure() -> i64
{
    let w = "ab";
    let mut v: Vec<i64> = [1, 2];
    if w == "ab" { v[0] = 0; }
    let held = "later";
    1 / v[0] + string_len(held)
}

@id("app.main")
fn main() -> i64 { taken() }
"#;

const CASES: &[(&str, &str, bool)] = &[
    // [1, 2] becomes [7 + 2, (2 + 1) * 3 + 2].
    ("branch.taken", "ok|101", false),
    // [1, 2] becomes [1, 2 * 3 + 2].
    ("branch.skipped", "ok|18", false),
    ("branch.returned", "ok|-1", false),
    ("branch.failure", "semaprax.arithmetic.v1|4", false),
];

#[test]
fn owned_text_branch_updates_roundtrip() {
    assert_roundtrip(SOURCE);
}

#[test]
fn owned_text_branch_updates_interpreter() {
    assert_interpreter(SOURCE, CASES);
}

#[test]
fn owned_text_branch_updates_native_settlement() {
    assert_native_settlement(SOURCE, CASES);
}
