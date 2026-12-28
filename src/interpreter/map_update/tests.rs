use super::*;
use std::cell::Cell;

thread_local! {
    /// Updates that the operation answered.
    pub(super) static TAKEN: Cell<usize> = const { Cell::new(0) };
}

const ORDER: &str = r#"@id("order")
record Order {
    @id("order.name")
    name: string,
    @id("order.amount")
    amount: i64,
}
"#;

/// The outcome, the steps, and how many updates took the operation. A counted
/// text budget is watched, so `source` runs every update node by node.
fn run(body: &str, budget: usize, source: bool) -> (Result<Value, String>, usize, usize) {
    let text = format!(
        "module test.updates;\n\n{ORDER}\n@id(\"main\")\nfn main() -> i64\n{{\n{body}\n}}\n"
    );
    let program = parse(&text, Path::new("updates.spx")).unwrap();
    assert!(verify::verify(&program).is_empty(), "{text}");
    let resolved = hir::resolve(&program).unwrap();
    let admitted = resolved
        .functions
        .iter()
        .map(|function| (function.id.as_str(), function))
        .collect();
    let entry = resolved
        .functions
        .iter()
        .find(|function| function.id.as_str() == "main")
        .unwrap();
    TAKEN.with(|taken| taken.set(0));
    let (outcome, steps, _, _) = evaluate_resolved_entry_with_utf8_budget(
        entry,
        &[],
        &admitted,
        &resolved,
        budget,
        false,
        if source {
            Utf8MaterializationBudget::Bytes(u64::MAX)
        } else {
            Utf8MaterializationBudget::UnlimitedLegacy
        },
    );
    let outcome = outcome.map_err(|flow| match flow {
        Flow::Failure(status) => format!("{status:?}"),
        Flow::Exhausted => "exhausted".to_owned(),
        _ => "other".to_owned(),
    });
    (outcome, steps, TAKEN.with(Cell::get))
}

/// `update` for each of the words `b a b c a b`, and a number of all entries.
fn counted(capacity: usize, update: &str) -> String {
    format!(
        "    let words: Vec<string> = [\"b\", \"a\", \"b\", \"c\", \"a\", \"b\"];
    let mut m: Map<string, i64> = map_new({capacity});
    let step = 2;
    let mut seen = 0;
    for word in words {{
        {update}
    }}
    let a = m.get_or(\"a\", 50);
    let b = m.get_or(\"b\", 60);
    let c = m.get_or(\"c\", 70);
    seen * 1000000 + a * 10000 + b * 100 + c"
    )
}

const UPDATES: [&str; 14] = [
    "m = map_add(m, word, 1);",
    "m = map_add(m, word, -3);",
    "m = map_add(m, \"a\", step);",
    "m[word] = 7;",
    "m[word] = step;",
    "let held = word.to_string(); m = map_add(m, held, step);",
    "m[word] = m.get_or(word, 0) + 1;",
    "m[word] = m.get_or(word, step) - step;",
    "m[word] = m.get_or(word, -1);",
    "m[\"a\"] = m.get_or(\"a\", 0) + 1;",
    "let held = word.to_string(); m[held] = m.get_or(held, 0) + 1;",
    "let count = m.get_or(word, 0); m[word] = count + 1;",
    "let count = m.get_or(word, 0) + 1; m[word] = count - step; seen += count;",
    "let k = word.to_string(); let count = m.get_or(k, 0) + 1; m = map_set(m, k, count);",
];

/// The first word runs the source, and every later one the operation. A form
/// that disagrees with its source is silently as slow as before, so each has to
/// be taken.
#[test]
fn every_update_agrees_with_its_source() {
    for update in UPDATES {
        let body = counted(8, update);
        let (expected, steps, taken) = run(&body, 100_000, true);
        assert!(expected.is_ok(), "{update}");
        assert_eq!(taken, 0, "{update}");
        assert_eq!(run(&body, 100_000, false), (expected, steps, 5), "{update}");
    }
}

/// `update` for each of six orders with the names `b a b c a b`.
fn ordered(capacity: usize, update: &str) -> String {
    counted(capacity, "").replace(
        "    for word in words {\n        \n    }\n",
        &format!(
            "    let mut orders: Vec<Order> = vec_with_capacity<Order>(8usize);
    for word in words {{
        orders = vec_push<Order>(orders, Order {{ name: word.to_string(), amount: 5 }});
    }}
    for borrow order in orders {{
        {update}
    }}
"
        ),
    )
}

/// The text of a row is a key and its number an amount, without a copy of the
/// text for a key that the map has.
#[test]
fn an_update_from_a_row_agrees_with_its_source() {
    for update in [
        "m = map_add(m, order.name, 1);",
        "m = map_add(m, string_from_str(order.name), order.amount);",
        "m = map_add(m, \"a\", order.amount);",
        "m[order.name] = order.amount;",
        "m[order.name] = m.get_or(order.name, 0) + order.amount;",
        "m[order.name] = m.get_or(order.name, order.amount) - step;",
        "let k = string_from_str(order.name); m[k] = m.get_or(k, 0) + order.amount;",
    ] {
        let body = ordered(8, update);
        let (expected, steps, _) = run(&body, 100_000, true);
        assert!(expected.is_ok(), "{update}");
        assert_eq!(run(&body, 100_000, false), (expected, steps, 5), "{update}");
        for budget in (1..steps).step_by(17) {
            let (expected, used, _) = run(&body, budget, true);
            let (outcome, taken, _) = run(&body, budget, false);
            assert_eq!((outcome, taken), (expected, used), "{update} {budget}");
        }
        let full = ordered(2, update);
        let (expected, steps, _) = run(&full, 100_000, true);
        let (outcome, used, _) = run(&full, 100_000, false);
        assert_eq!((outcome, used), (expected, steps), "{update}");
    }
}

/// A step budget ends the run where it ends the source.
#[test]
fn a_budget_ends_an_update_where_the_source_ends() {
    for update in [UPDATES[6], UPDATES[12]] {
        let body = counted(8, update);
        let (_, steps, _) = run(&body, 100_000, true);
        for budget in (1..=steps).step_by(5) {
            let (expected, used, _) = run(&body, budget, true);
            let (outcome, taken, _) = run(&body, budget, false);
            assert_eq!((outcome, taken), (expected, used), "{update} {budget}");
        }
    }
}

/// A full map and an overflow keep the status and the last step of the source.
#[test]
fn a_failing_update_runs_its_source() {
    let huge = "9223372036854775807";
    for (capacity, update) in [
        (2, "m = map_add(m, word, 1);".to_owned()),
        (2, "m[word] = m.get_or(word, 0) + 1;".to_owned()),
        (8, format!("m = map_add(m, word, {huge});")),
        (8, format!("m[word] = m.get_or(word, 0) + {huge};")),
        (
            8,
            format!("let n = m.get_or(word, 0); m[word] = n + {huge};"),
        ),
    ] {
        let body = counted(capacity, &update);
        let (expected, steps, _) = run(&body, 100_000, true);
        assert!(expected.is_err(), "{update}");
        let (outcome, used, taken) = run(&body, 100_000, false);
        assert_eq!((outcome, used), (expected, steps), "{update}");
        assert!(taken > 0, "{update}");
    }
}

/// A copied key that is read later keeps its text, so its copy stays a statement
/// before the update. A value from elsewhere is only stored, and a computed one
/// stays with the source.
#[test]
fn neighbouring_statements_keep_their_meaning() {
    for (update, taken) in [
        ("let k = word.to_string(); let n = m.get_or(k, 0) + 1; m = map_set(m, k, n); seen += string_len(k);", 5),
        ("let n = m.get_or(\"a\", 0) + 1; m[word] = n;", 5),
        ("m[word] = string_len(word);", 0),
        ("if m.contains_key(word) { seen += m[word]; } m[word] = 3;", 5),
    ] {
        let body = counted(8, update);
        let (expected, steps, _) = run(&body, 100_000, true);
        assert!(expected.is_ok(), "{update}");
        assert_eq!(run(&body, 100_000, false), (expected, steps, taken), "{update}");
    }
}
