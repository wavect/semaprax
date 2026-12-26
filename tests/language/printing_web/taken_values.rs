//! `v.pop()` as a value, `i64(text)`, `map_new()`, a push onto a list of tuples
//! and a last arm without its `,`, on the interpreter, native C11 and the
//! default web package (#3036).

use super::default_prints;
use semaprax::{format, formatted, graph, parse, verify};
use std::path::Path;

const POPPED: &str = r#"module app.taken;

permit { process.stdout.write }

fn twice(n: i64) -> i64 { n * 2 }

fn top(n: i64) -> i64
{
    let mut v: Vec<i64> = [n];
    match v.pop() { None => 0, Some(x) => x + 1 }
}

fn calculate(text: borrow str) -> Option<i64>
{
    let mut stack = [];
    for token in text.split(" ") {
        if let Some(n) = string_to_i64(token) {
            stack.push(n);
        } else if stack.len() < 2 {
            return None;
        } else {
            let b = stack.pop();
            let a = stack.pop();
            stack.push(match token { "+" => a + b, "-" => a - b, _ => a * b });
        }
    }
    if stack.len() == 1 { Some(stack.pop()) } else { None }
}

@id("app.taken.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let mut v: Vec<i64> = [1, 2, 3, 4, 5, 6, 7, 8, 9];
    println("{}", v.pop() - v.pop() * 2);
    println("{} {}", twice(v.pop()), v.pop());
    if v.len() > 9 && v.pop() == 5 { println("never"); }
    if v.pop() == 5 { println("five {}", v.len()); }
    match v.pop() { Some(x) => println("some {}", x), None => println("none") }
    if let Some(x) = v.pop() { println("let {}", x); } else { println("empty"); }
    println("{} {}", v.pop().unwrap(), v.pop().unwrap_or(-1));
    println("{}", v.pop().unwrap_or(-1));
    let mut to: Vec<i64> = [];
    let mut from: Vec<i64> = [5, 6, 7];
    let mut sum = 0;
    for _ in 0..2 { to.push(from.pop()); sum += to[0]; }
    to[0] = from.pop();
    println("{} {} {} {}", to[0], to[1], from.len(), sum);
    let mut names: Vec<string> = ["a", "b", "c"];
    while let Some(name) = names.pop() { println("{}", name); }
    println("{}", top(4));
    for input in ["3 4 + 2 *", "5 1 2 + -", "1 +"] {
        match calculate(input) {
            Some(n) => println("{} = {}", input, n),
            None => println("{} = error", input),
        }
    }
    0
}
"#;

const POPPED_OUTPUT: &str = "-7\n14 6\nfive 4\nsome 4\nlet 3\n2 1\n-1\n5 6 0 14\nc\nb\na\n5\n\
                             3 4 + 2 * = 14\n5 1 2 + - = 2\n1 + = error\n";

const READ: &str = r#"module app.read;

permit { process.stdout.write }

fn total(line: borrow str) -> f64
{
    let parts = line.split(" ");
    float(int(parts[0])) * f64(parts[1])
}

@id("app.read.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let mut counts = map_new();
    for line in ["ann 3", "bob -4", "ann 9"] {
        let parts = line.split(" ");
        counts[parts[0]] = i64(parts[1]);
    }
    println("{} {}", counts["ann"], counts["bob"]);
    println("{:.2}", total("3 2.5"));
    println("{} {}", i64(2.0), string_to_i64("17").unwrap());
    let mut queue = [(0, 0, 0)];
    let mut head = 0;
    while head < queue.len() {
        let (row, column, steps) = queue[head];
        head += 1;
        if row < 2 { queue.push((row + 1, column, steps + 1)); }
        if column < 2 && row == 0 { queue.push((row, column + 1, steps + 1)); }
    }
    let mut words = [("a", 1)];
    for i in 0..3 { words.push(("b", i)); }
    println("{} {} {}", head, words.len(), words[3].1);
    0
}
"#;

fn canonical(source: &str) -> String {
    let path = Path::new("taken.spx");
    let program = parse(source, path).unwrap_or_else(|error| panic!("{error}"));
    let errors: Vec<_> = verify::verify(&program)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}\n{source}");
    let text = format::canonical(&program);
    assert_eq!(format::canonical(&parse(&text, path).unwrap()), text);
    text
}

fn in_main(body: &str) -> String {
    format!("module m;\n@id(\"m.main\")\nfn main() -> i64\n{{\n    {body}\n}}\n")
}

#[test]
fn a_pop_is_a_value_where_one_stands() {
    let text = canonical(POPPED);
    default_prints(&text, 0, POPPED_OUTPUT);
    let written = formatted(POPPED, Path::new("taken.spx")).unwrap();
    default_prints(&written, 0, POPPED_OUTPUT);
}

#[test]
fn a_pop_has_the_explicit_forms() {
    let list = "let mut v: Vec<i64> = [1, 2];\n    ";
    for (body, form) in [
        (
            "v.pop() + 1",
            "= vec_get<i64>(v, vec_len<i64>(v) - 1usize); v = vec_pop<i64>(v);",
        ),
        (
            "match v.pop() { Some(x) => x, None => 0 }",
            "if vec_len<i64>(v) != 0usize { let x = vec_get<i64>(v, vec_len<i64>(v) - 1usize); \
             v = vec_pop<i64>(v); x } else { 0 }",
        ),
    ] {
        let text = canonical(&in_main(&format!("{list}{body}")));
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(line.contains(form), "{form}\n{text}");
    }
    // A whole `let` keeps its two statements.
    let text = canonical(&in_main(&format!("{list}let x = v.pop();\n    x")));
    assert!(
        text.contains("let x = vec_get<i64>(v, vec_len<i64>(v) - 1usize);\n    v = vec_pop"),
        "{text}"
    );
}

#[test]
fn a_number_a_map_and_a_row_come_from_their_values() {
    let output = "9 -4\n7.50\n2 17\n9 4 2\n";
    default_prints(&canonical(READ), 0, output);
    // A function of the file keeps its name.
    let own = "module m;\nfn int(n: i64) -> i64 { n + 1 }\n@id(\"m.main\")\nfn main() -> i64\n{\n    int(4)\n}\n";
    assert!(canonical(own).contains("int(4)"));
    let kept = canonical(&in_main("let x = 4;\n    i64(x)"));
    assert!(!kept.contains("i64_from_text"), "{kept}");
}

/// The type after `as` is no name of the file, so `f64(text)` keeps its
/// meaning next to a cast (#3036).
#[test]
fn a_cast_leaves_the_function_of_its_type() {
    let source = r#"module m;

permit { process.stdout.write }

@id("m.item")
record Item {
    @id("m.item.name") name: string,
    @id("m.item.count") count: i64,
    @id("m.item.price") price: f64,
}

@id("m.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let mut items: Vec<Item> = [];
    for line in ["bolt,3,2.5", "nut,4,0.25"] {
        let parts = line.split(",");
        let count = i64(parts[1]);
        let price = f64(parts[2]);
        items.push(Item { name: parts[0], count: count, price: price });
    }
    let mut total = 0.0;
    for item in items { total += item.count as f64 * item.price; }
    println("{} {:.2} {}", items.len(), total, total as i64 + int("1"));
    0
}
"#;
    default_prints(&canonical(source), 0, "2 8.50 9\n");
}

#[test]
fn only_the_last_arm_may_end_without_a_comma() {
    let text = canonical(&in_main("let x = 1;\n    match x { 0 => 0, _ => 1 }"));
    assert!(text.contains("_ => 1,"), "{text}");
    let source = in_main("let x = 1;\n    match x { 0 => 0 _ => 1, }");
    let error = parse(&source, Path::new("taken.spx")).unwrap_err();
    assert_eq!(error.code, "SPX-P106");
    assert_eq!(error.message, "expected `,` after match arm");
}

/// `Some(x)` names the element itself. The generated name of `v.pop()` goes to the
/// next value that needs one, so the canonical text gives every later name again.
#[test]
fn a_named_element_leaves_no_gap_in_the_generated_names() {
    let taken = |uses: &str| {
        format!(
            "module app.names;\n\n@id(\"app.names.taken\")\nfn taken() -> i64\n{{\n    let mut v = [3, 1, 2];\n    let mut n = 0;\n    {uses}\n    n\n}}\n\n@id(\"app.names.later\")\nfn later() -> i64\n{{\n    let q = [4, 5];\n    q[0]\n}}\n\n@id(\"app.names.main\")\nfn main() -> i64\n{{\n    taken() + later()\n}}\n"
        )
    };
    for uses in [
        "while let Some(x) = v.pop() { n += x; }",
        "if let Some(x) = v.pop() { n += x; }",
        "n = match v.pop() { Some(x) => x, None => 0 };",
        "n = match v.pop() { Some(x) => { let w = [x]; w[0] }, None => 0 };",
    ] {
        let path = Path::new("names.spx");
        let first = parse(&taken(uses), path).unwrap_or_else(|error| panic!("{uses}: {error}"));
        assert!(verify::verify(&first).is_empty(), "{uses}");
        let canonical = format::canonical(&first);
        let again = parse(&canonical, path).unwrap_or_else(|error| panic!("{canonical}: {error}"));
        assert_eq!(format::canonical(&again), canonical, "{uses}");
        let graph = graph::to_json(&first).unwrap();
        assert_eq!(graph, graph::to_json(&again).unwrap(), "{uses}");
        // Every number up to the highest one is in use.
        let names: std::collections::BTreeSet<u32> = graph
            .split("\"_if")
            .skip(1)
            .filter_map(|rest| rest.split('"').next()?.parse().ok())
            .collect();
        let highest = names.last().copied().unwrap_or(0);
        assert_eq!(names.len(), highest as usize, "{uses}: {names:?}");
    }
}
