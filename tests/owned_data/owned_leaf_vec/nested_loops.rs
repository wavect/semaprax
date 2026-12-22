//! `for` over a vector inside another loop (#2911): scalar vectors, record
//! vectors and both inside `while` and range loops, with one result and exact
//! release on every engine.
use super::item_vectors::{run, source};
use semaprax::{format, graph};

const TABLES: &str = r#"@id("items.pairs") fn pairs(left: borrow Vec<i64>, right: borrow Vec<i64>) -> i64 {
    let mut sum = 0;
    for x in left {
        for y in right { sum += x * y; }
    }
    sum
}
"#;

fn nested(body: &str) -> String {
    format!("{}{TABLES}", source(body))
}

#[test]
fn nested_vector_loops_agree_on_every_engine() {
    for body in [
        // Two scalar vectors, and one vector against itself.
        "    let left: Vec<i64> = [1, 2, 3];
    let right: Vec<i64> = [2, 4];
    pairs(left, right) + pairs(right, right) - 30",
        // Three levels with `continue` and `break` in the inner ones.
        "    let a: Vec<i64> = [1, 2, 3];
    let mut seen = 0;
    for x in a {
        for y in a {
            if y == 2 { continue; }
            for z in a {
                if z == 3 { break; }
                seen += x * y * z;
            }
        }
        if x == 2 { break; }
    }
    seen + 6",
        // Inside a range and a `while` loop.
        "    let mut sum = 0;
    let row: Vec<i64> = [1, 1];
    for i in 0..3 {
        for x in row { sum += x * i; }
    }
    let mut round = 0;
    let twelve: Vec<i64> = [4, 8];
    while round < 3 {
        for x in twelve { sum += x; }
        round += 1;
    }
    sum",
        // Records inside records: both rows stay readable, and one vector may
        // be compared with itself.
        "    let items = stock();
    let mut sum = 0;
    for item in items {
        for other in items {
            if item.price < other.price && size(item.name) < 4 { sum += other.price - item.price; }
        }
    }
    sum - 12",
        // Records inside scalars, scalars inside records, and row loans of the
        // outer row from the inner loop.
        "    let items = stock();
    let weights: Vec<i64> = [1, 2];
    let mut sum = 0;
    for weight in weights {
        for item in items { sum += item.price * weight; }
    }
    for item in items {
        for weight in weights { sum += double(item) * weight; }
        for borrow other at index in items {
            if index == 0usize { sum += double(item) + double(other); }
        }
    }
    sum - 438",
        // A record vector renewed between the inner loops of one iteration.
        "    let mut items: Vec<Item> = vec_with_capacity<Item>(4usize);
    let mut sum = 0;
    for i in 0..3 {
        items = vec_push<Item>(items, Item { name: \"ab\", price: i });
        for item in items { sum += item.price + size(item.name); }
    }
    sum + 26",
    ] {
        run(&nested(body), None);
    }
}

#[test]
fn an_inner_failure_releases_the_owners_of_every_level() {
    run(
        &nested(
            "    let items = stock();
    let mut sum = 0;
    for item in items {
        let copy = string_from_str(item.name);
        for other in items {
            let inner = string_from_str(other.name);
            sum += checked(other.price);
        }
    }
    sum",
        ),
        Some(("semaprax.contract.v1", 1, "9")),
    );
}

#[test]
fn nested_loops_round_trip_with_equal_graphs() {
    let text = nested(
        "    let items = stock();
    let mut sum = 0;
    for item in items { for other in items { sum += item.price - other.price; } }
    sum",
    );
    let ast = semaprax::check(&text, "nested.spx").unwrap();
    let canonical = format::canonical(&ast);
    assert!(canonical.contains("for y in right {"), "{canonical}");
    let again = semaprax::check(&canonical, "nested.spx").unwrap();
    assert_eq!(format::canonical(&again), canonical);
    let json = graph::to_json(&ast).unwrap();
    assert_eq!(json, graph::to_json(&again).unwrap());
    graph::verify_json(&ast, &json).unwrap();
}

#[test]
fn changed_sources_and_mixed_byte_loops_stay_refused() {
    for body in [
        // Any enclosing traversal still freezes its vector.
        "    let mut a: Vec<i64> = [1]; let b: Vec<i64> = [2];
    for x in a { for y in b { a = vec_clear<i64>(a); } } 0",
        "    let mut items = stock();
    for item in items { for other in items { items = stock(); } } 0",
        "    let items = stock();
    for item in items { for other in items { let kept = item; } } 0",
        // Byte views nest only in byte loops.
        "    let a: Vec<i64> = [1]; let text = \"ab\"; let view = str_as_bytes(string_as_str(text));
    for x in a { for byte in view { } } 0",
        "    let a: Vec<i64> = [1]; let text = \"ab\"; let view = str_as_bytes(string_as_str(text));
    for byte in view { for x in a { } } 0",
        "    let text = \"ab\"; let view = str_as_bytes(string_as_str(text)); let mut i = 0;
    while i < 1 { let part = byte_range(view, 0usize, 1usize); for byte in part { } i += 1; } 0",
        // The item name of an enclosing loop stays taken.
        "    let a: Vec<i64> = [1]; for x in a { for x in a { } } 0",
    ] {
        let found = semaprax::check(&nested(body), "nested.spx").unwrap_err();
        assert!(
            found
                .iter()
                .any(|item| matches!(item.code, "SPX-T284" | "SPX-T209" | "SPX-T265")),
            "{body}: {found:?}"
        );
    }
}
