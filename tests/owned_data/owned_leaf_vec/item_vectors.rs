//! `Vec<Item>` for a record with owned fields, written as a first attempt
//! writes it (#2901): fields without `@id`, a `let mut` vector and a plain
//! `for item in items`. Every engine agrees and releases every element, also
//! when an iteration fails or leaves the loop early.
use super::HOST;
use semaprax::{format, graph, interpreter, wasm};
use std::process::Command;

const HELPERS: &str = r#"module app.items;
@id("items.item") record Item { name: string, price: i64 }
@id("items.total") fn total(items: borrow Vec<Item>) -> i64 {
    let mut sum = 0;
    for item in items { sum += item.price; }
    sum
}
@id("items.size") fn size(name: borrow str) -> i64 { str_len_bytes(name) }
@id("items.double") fn double(item: borrow Item) -> i64 { item.price * 2 }
@id("items.checked") fn checked(price: i64) -> i64 requires price < 30 { price }
@id("items.stock") fn stock() -> Vec<Item> {
    let mut items: Vec<Item> = vec_with_capacity<Item>(4usize);
    items = vec_push<Item>(items, Item { name: "pen", price: 3 });
    items = vec_push<Item>(items, Item { name: "book", price: 30 });
    items = vec_push<Item>(items, Item { name: "", price: 9 });
    items
}
"#;

pub(super) fn run(source: &str, failure: Option<(&str, u32, &str)>) {
    let root = crate::temp_dir::TempDir::new("item-vectors");
    let path = root.join("app.spx");
    std::fs::write(&path, source).unwrap();
    let ast = semaprax::check(source, &path).unwrap_or_else(|found| panic!("{found:?}\n{source}"));
    // As `semaprax run` does: a call that passes a text needs the second route.
    let options = Default::default();
    let result = interpreter::interpret(&path, "app.main", &[], &options)
        .or_else(|_| interpreter::internal_strings::interpret(&path, "app.main", &[], &options))
        .unwrap();
    let wire: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
    let outcome = &wire["payload"]["outcome"];
    if let Some((domain, code, _)) = failure {
        assert_eq!(outcome["status"]["domain_id"], domain, "{outcome}");
        assert_eq!(outcome["status"]["code"], code);
        super::super::nested_collection_record::failure::native_failure(&ast, &root, domain, code);
    } else {
        assert_eq!(outcome["value"], "42", "{outcome}\n{source}");
        super::super::owned_collection_outcome::run_native(&ast, &root);
    }
    let module = root.join("app.wasm");
    std::fs::write(&module, wasm::emit_module(&ast).unwrap()).unwrap();
    let (status, value) = failure.map_or(("0", "42"), |(_, _, token)| (token, "0"));
    let output = Command::new("node")
        .arg(HOST)
        .arg(&module)
        .args([status, value, "none"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{source}",
        String::from_utf8_lossy(&output.stderr)
    );
}

pub(super) fn source(body: &str) -> String {
    format!("{HELPERS}@id(\"app.main\") fn main() -> i64 {{\n{body}\n}}\n")
}

#[test]
fn plain_loops_read_scalars_and_text_of_owned_records_on_every_engine() {
    for body in [
        "    let items = stock();\n    total(items)",
        // The vector just built, and a loan of the whole row.
        "    let mut items = stock();
    let mut twice = 0;
    for item in items { twice += double(item); }
    items = vec_push<Item>(items, Item { name: \"cap\", price: 1 });
    twice / 2 + vec_len_i64(items) - 4",
        // `str` views reach helpers, comparisons and owned copies.
        "    let items = stock();
    let mut names = \"\";
    let mut best = 0;
    for item in items {
        if item.price > best && size(item.name) == 4 { best = item.price; }
        let copy = string_from_str(item.name);
        names = string_concat(names, copy);
    }
    best + str_len_bytes(string_as_str(names)) + 5",
        // A second vector of records built from the first.
        "    let items = stock();
    let mut dear: Vec<Item> = vec_with_capacity<Item>(4usize);
    for item in items {
        if item.price > 5 {
            dear = vec_push<Item>(dear, Item { name: string_from_str(item.name), price: item.price + 1 });
        }
    }
    total(dear) + 1",
        // Leaving early still releases both owners.
        "    let items = stock();
    for item in items {
        let kept = string_from_str(item.name);
        if item.price == 30 { return size(string_as_str(kept)) + 38; }
    }
    0",
    ] {
        let body = body
            .replace("vec_len_i64(items)", "i64_from_usize(vec_len<Item>(items))");
        run(&source(&body), None);
    }
}

/// Every field may own its text or bytes, up to the eight of a record.
#[test]
fn a_record_of_many_texts_is_stored() {
    let texts = r#"module app.events;
@id("e.event") record Event { kind: string, person: string, book: string, day: i64 }
@id("e.full") record Full {
    a: Bytes, b: string, c: Bytes, d: string, e: Bytes, f: string, g: Bytes, h: Bytes,
}
@id("e.full.of") fn full(a: own Bytes, b: string) -> Full {
    Full {
        a: a, b: b, c: bytes_zeroed(1usize), d: "dd", e: bytes_zeroed(2usize),
        f: "", g: bytes_zeroed(0usize), h: bytes_zeroed(3usize),
    }
}
@id("app.main") fn main() -> i64 {
    let mut events: Vec<Event> = vec_with_capacity<Event>(2usize);
    events = vec_push<Event>(events, Event { kind: "borrow", person: "bob", book: "Emma", day: 2 });
    events = vec_push<Event>(events, Event { kind: "borrow", person: "ann", book: "Dune", day: 1 });
    events = vec_reserve_owned<Event>(events, 2usize);
    events = vec_push<Event>(events, Event { kind: "return", person: "ann", book: "Dune", day: 3 });
    let sorted = vec_sort_owned<Event>(events);
    let copy = vec_clone_at<Event>(sorted, 2usize);
    let changed = vec_replace<Event>(sorted, 0usize, copy);
    let mut total = 0;
    for event in changed {
        total += event.day * string_len(event.person) + string_len(event.book);
    }
    let mut rows: Vec<Full> = vec_with_capacity<Full>(3usize);
    rows = vec_push<Full>(rows, full(bytes_zeroed(2usize), "z"));
    rows = vec_push<Full>(rows, full(bytes_zeroed(1usize), "y"));
    let ordered = vec_sort_owned<Full>(rows);
    for row in ordered {
        total = total * 2 + string_len(row.b) + string_len(row.d) + string_len(row.f);
    }
    total - TOTAL + 42
}
"#;
    // Sorted by kind, then person: the days are 1, 2 and 3, and the first row
    // becomes a copy of the last.
    let events = (3 * 3 + 4) + (2 * 3 + 4) + (3 * 3 + 4);
    let total = (events * 2 + 3) * 2 + 3;
    run(&texts.replace("TOTAL", &total.to_string()), None);
}

#[test]
fn a_failure_inside_an_iteration_releases_every_element() {
    // The second element breaks the contract while the iteration owns a copy
    // and an accumulating vector is half built.
    run(
        &source(
            "    let items = stock();
    let mut seen: Vec<Item> = vec_with_capacity<Item>(4usize);
    let mut sum = 0;
    for item in items {
        let name = string_from_str(item.name);
        sum += checked(item.price);
        seen = vec_push<Item>(seen, Item { name: name, price: sum });
    }
    sum",
        ),
        Some(("semaprax.contract.v1", 1, "9")),
    );
    // The accumulating vector itself refuses the third element.
    run(
        &source(
            "    let items = stock();
    let mut seen: Vec<Item> = vec_with_capacity<Item>(2usize);
    for item in items {
        seen = vec_push<Item>(seen, Item { name: string_from_str(item.name), price: 1 });
    }
    total(seen)",
        ),
        Some(("semaprax.vec.v1", 1, "13")),
    );
}

#[test]
fn canonical_source_names_the_loan_and_keeps_the_graph() {
    let ast = semaprax::check(
        &source("    let items = stock();\n    total(items)"),
        "items.spx",
    )
    .unwrap();
    let canonical = format::canonical(&ast);
    assert!(
        canonical.contains("for borrow item in items {"),
        "{canonical}"
    );
    let again = semaprax::check(&canonical, "items.spx").unwrap();
    assert_eq!(format::canonical(&again), canonical);
    assert_eq!(
        graph::to_json(&ast).unwrap(),
        graph::to_json(&again).unwrap()
    );
}

#[test]
fn refusals_name_the_missing_identity_the_shape_or_the_reading_form() {
    let base = source("    let items = stock();\n    total(items)");
    // A file whose types all have no identity is given them.
    let unnamed = base.replace("@id(\"items.item\") ", "");
    run(&unnamed, None);
    for (text, code, help) in [
        (
            format!("{unnamed}@id(\"items.tag\") record Tag {{ n: i64 }}\n"),
            "SPX-T281",
            "add `@id(\"your.namespace.item\")` before `record Item`",
        ),
        (
            base.replace(
                "name: string, price: i64",
                "name: string, price: i64, a: Vec<string>",
            ),
            "SPX-T281",
            "a record that holds a vector has an `@id`, and so does each of its fields",
        ),
        (
            base.replace(
                "total(items)\n}",
                "let first = vec_get<Item>(items, 0usize); 0\n}",
            ),
            "SPX-T281",
            "for borrow item in items",
        ),
        (
            base.replace("sum += item.price;", "let kept = item;"),
            "SPX-T284",
            "",
        ),
    ] {
        assert_ne!(text, base);
        let found = semaprax::check(&text, "items.spx").unwrap_err();
        assert!(
            found
                .iter()
                .any(|item| item.code == code && item.help.as_deref().unwrap_or("").contains(help)),
            "{code} {help}: {found:?}"
        );
    }
    // The loop body may not replace the vector it reads.
    let text = source(
        "    let mut items = stock();
    for item in items { items = stock(); }
    0",
    );
    let found = semaprax::check(&text, "items.spx").unwrap_err();
    assert!(
        found.iter().any(|item| item.code == "SPX-T284"),
        "{found:?}"
    );
}

/// The push behind the loop makes `a` the latest owner, so exits before and
/// behind it release the two vectors in opposite orders.
#[test]
fn a_plain_loop_before_the_renewal_of_an_older_vector_builds_on_every_engine() {
    let body = |capacity: u32| {
        format!(
            "    let mut a = vec_with_capacity<i64>({capacity}usize);
    let mut b = vec_with_capacity<i64>(4usize);
    let mut i = 0;
    while i < 3 {{
        i = i + 1;
        a = vec_push<i64>(a, i);
        b = vec_push<i64>(b, i);
    }}
    a = vec_push<i64>(a, 1);
    i64_from_usize(vec_len<i64>(a) + vec_len<i64>(b)) + 35"
        )
    };
    run(&source(&body(4)), None);
    // The third iteration, and the push behind the loop.
    for capacity in [2, 3] {
        run(&source(&body(capacity)), Some(("semaprax.vec.v1", 1, "13")));
    }
}
