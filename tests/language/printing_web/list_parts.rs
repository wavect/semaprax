//! A part of a list `v[a..b]`, `v.remove(i)`, a text inside a field of a
//! template, and the type of a list of objects (#3068).

use super::default_prints;
use semaprax::diagnostic::Diagnostic;
use semaprax::{format, graph, parse, verify};
use std::path::Path;

const PARTS: &str = r#"record Row { x: i64, s: string }
record Shop { names: Vec<string>, n: i64, items: Vec<i64> }

fn digits(v: Vec<i64>) -> i64 {
    let mut t = 0;
    for x in v { t = t * 10 + x; }
    t
}

fn tail(v: Vec<i64>) -> Vec<i64> { v[1..] }

fn shifted() {
    let mut v = [4, 5, 6, 7];
    v = v[1..];
    v[0] = 9;
    println(digits(v));
}

fn stocked() {
    let mut shop = Shop { names: ["k"], n: 0, items: [1, 2, 3] };
    shop.items = shop.items[1..];
    shop.items.push(8);
    println(digits(shop.items[..2]));
    println(digits(shop.items));
}

fn main() {
    let v = [4, 5, 6, 7];
    let n = 1;
    println(digits(v[1..3]));
    println(digits(v[..2]));
    println(digits(v[2..]));
    println(digits(v[..]));
    println(digits(v[n..v.len() - 1]));
    println(digits(v[n..=2]));
    println(digits(tail(v)));
    println("{v[1..3].len()}");
    println(v[..2].sum());
    let words = ["a", "b", "c"];
    let last = words[1..];
    println(last.join("-"));
    let rows = [Row { x: 1, s: "p" }, Row { x: 2, s: "q" }, Row { x: 3, s: "r" }];
    let some = rows[1..];
    println("{some.len()} {some[0].s} {some[1].x}");
    for x in v[2..] { println(x); }
    shifted();
    stocked();
}
"#;

const REMOVED: &str = r#"record Row { x: i64, s: string }
class Queue {
    names: Vec<string>,
    fn take(self) -> string { self.names.remove(0) }
}

fn main() {
    let mut low = [-3, 8];
    println(low.remove(0));
    let mut v = [4, 5, 6, 7];
    let x = v.remove(1);
    println("{x} {v.len()} {v[0]}{v[1]}{v[2]}");
    v.remove(v.len() - 1);
    println("{v.len()} {v.remove(0) + 1} {v[0]}");
    let mut names = ["a", "b", "c"];
    while names.len() > 0 {
        let name = names.remove(0);
        println(name);
    }
    let mut rows = [Row { x: 1, s: "p" }, Row { x: 2, s: "q" }];
    let row = rows.remove(0);
    println("{row.s}{row.x} {rows.len()} {rows[0].s}");
    let mut grid: Vec<Vec<i64>> = [[1, 2], [3, 4]];
    let first = grid.remove(0);
    println("{first[1]} {grid[0][0]}");
    let mut line = "x,y,z".split(",");
    let head = line.remove(0);
    println("{head} {line.len()}");
    let mut queue = Queue { names: ["m", "n"] };
    println("{} {} {}", queue.take(), queue.take(), queue.names.len());
}
"#;

const QUOTES: &str = r#"fn main() {
    let ages = {"ann": 4, "bob": 5};
    let names = ["a", "b"];
    println("{ages["ann"]} years");
    println(f"{ages["ann"] + ages["bob"]:>4}|{names.join(", ")}|{names.join("-")}");
    let line: string = f"<{names.join("")}>";
    println(line);
    println("{names.join(" - ")}, {names.join(".")}, {names.join("; ")}");
    println("{\"plain\"}");
    println("{a[" + "]}");
}
"#;

const OBJECTS: &str = r#"class Bag {
    items: Vec<i64>,
    n: i64,
    fn new() -> Self { Self { items: [], n: 0 } }
    fn count(self) -> i64 { self.n }
}
class Counter { n: i64, fn bump(self, by: i64) { self.n += by; } }

fn main() {
    let bags = [Bag::new(), Bag { items: [], n: 3 }];
    println("{bags.len()} {bags[1].count()}");
    let mut counters = [Counter { n: 1 }, Counter { n: 5 }];
    for i in 0..counters.len() { counters[i].bump(i as i64 + 1); }
    counters[1].bump(10);
    println("{counters[0].n} {counters[1].n}");
}
"#;

#[test]
fn a_part_of_a_list_is_a_new_list() {
    // 4 5 6 7; `v` loses its first element and 5 becomes 9.
    default_prints(
        PARTS,
        0,
        "56\n45\n67\n4567\n56\n56\n567\n2\n9\nb-c\n2 q 3\n6\n7\n967\n23\n238\n",
    );
}

#[test]
fn remove_gives_the_element_and_keeps_the_order() {
    default_prints(
        REMOVED,
        0,
        "-3\n5 3 467\n2 5 6\na\nb\nc\np1 1 q\n2 3\nx 2\nm n 0\n",
    );
}

#[test]
fn a_field_of_a_template_holds_a_text() {
    default_prints(
        QUOTES,
        0,
        "4 years\n   9|a, b|a-b\n<ab>\na - b, a.b, a; b\n{\"plain\"}\n{a[]}\n",
    );
}

#[test]
fn a_list_of_objects_knows_its_class() {
    default_prints(OBJECTS, 0, "2 3\n2 17\n");
}

#[test]
fn the_canonical_text_is_the_same_program() {
    for source in [PARTS, REMOVED, QUOTES, OBJECTS, OPERANDS] {
        let path = Path::new("parts.spx");
        let program = parse(source, path).unwrap();
        let text = format::canonical(&program);
        let again = parse(&text, path).unwrap();
        assert_eq!(text, format::canonical(&again));
        assert_eq!(
            graph::to_json(&program).unwrap(),
            graph::to_json(&again).unwrap()
        );
    }
}

/// Outside the list both fail as `v[i]` does.
#[test]
fn a_place_outside_the_list_fails() {
    for body in [
        "let w = v[1..9]; println(w.len());",
        "let w = v[-1..1]; println(w.len());",
        "let x = v.remove(2); println(x);",
        "let x = v.remove(-1); println(x);",
        "v.remove(2); println(v.len());",
    ] {
        let source = format!("fn main() {{ let mut v = [4, 5]; {body} }}\n");
        let run = crate::probes::run_cli(&source, "list-parts-outside", false);
        assert!(!run.status.success(), "{body}");
        assert!(run.stdout.is_empty(), "{body}");
    }
}

fn refusals(source: &str) -> Vec<Diagnostic> {
    match parse(source, Path::new("parts.spx")) {
        Err(error) => vec![error],
        Ok(program) => verify::verify(&program)
            .into_iter()
            .filter(|item| item.severity.is_error())
            .collect(),
    }
}

#[test]
fn what_has_no_part_is_refused() {
    for (body, code, form) in [
        (
            "let s = \"abc\"; println(s[0..1]);",
            "SPX-P106",
            "string_slice(s, 1, 3)",
        ),
        (
            "let mut v = [[1], [2]]; let n = v.remove(0).len(); println(n);",
            "SPX-T203",
            "Vec<",
        ),
        (
            "let mut v: Vec<string> = [\"a\"]; println(v.remove(0).len());",
            "SPX-P106",
            "let taken = v.remove(…);",
        ),
    ] {
        let found = refusals(&format!("fn main() {{ {body} }}\n"));
        assert!(
            found.iter().any(|row| {
                row.code == code && row.help.as_deref().is_some_and(|help| help.contains(form))
            }),
            "{body}: {found:?}"
        );
    }
    let fixed = "fn main() { let v = [1, 2]; v.remove(0); println(v.len()); }\n";
    assert!(!refusals(fixed).is_empty());
}

const OPERANDS: &str = r#"fn noisy(tag: i64, v: i64) -> i64 { println("{} {}", tag, v); v }
fn f(v: Vec<i64>) -> i64 {
    noisy(1, v[1..].sum()) + noisy(2, v.filter(|x| x > 4).max())
}
fn main() {
    let v = [4, 5, 7];
    if noisy(3, 2) > 1 && v[..2].contains(5) { println(f(v)); }
    if false && v[..9].contains(7) { println("unreachable"); }
    if true || v[..9].contains(7) { println("skipped"); }
    let mut tag = 4;
    println(noisy(tag, v.map(|x| { tag += 1; x }).sum()));
    println(tag);
}
"#;

/// Each loop runs where the argument is evaluated. Moving it before the
/// statement would either index out of bounds or print 7 in place of 4.
#[test]
fn a_part_is_read_where_it_stands() {
    default_prints(OPERANDS, 0, "3 2\n1 12\n2 7\n19\nskipped\n4 16\n16\n7\n");
}

#[test]
fn delimited_method_receivers_print_even_when_the_method_is_unknown() {
    let path = Path::new("method.spx");
    for receiver in ["{ n }", "n + 1", "if n > 0 { n } else { 1 }"] {
        let source = format!(
            "fn f(n: i64) -> i64 {{ n + ({receiver}).missing(1) }}\nfn main() {{ println(f(1)); }}\n"
        );
        let program = parse(&source, path).unwrap();
        let text = format::canonical(&program);
        assert!(text.contains(").missing(1)"), "{text}");
        assert_eq!(text, format::canonical(&parse(&text, path).unwrap()));
        let errors = refusals(&source);
        assert!(errors.iter().any(|e| e.code == "SPX-T203"), "{errors:?}");
    }
}
