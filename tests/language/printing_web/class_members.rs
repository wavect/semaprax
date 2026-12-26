//! Classes that own lists, maps and texts, and methods that change them
//! (#3068): the change is one of the name that the method is called on, and a
//! change that would be lost is refused. Expected bytes are worked out by hand.

use super::default_prints;
use semaprax::diagnostic::Diagnostic;
use semaprax::{format, graph, parse, verify};
use std::path::Path;

const LRU: &str = r#"class LruCache {
    capacity: i64,
    values: Map<i64, i64>,
    keys: Vec<i64>,

    fn new(capacity: i64) -> LruCache {
        LruCache { capacity: capacity, values: {}, keys: [] }
    }

    fn touch(&mut self, key: i64) {
        self.keys = self.keys.filter(|k| k != key);
        self.keys.push(key);
    }

    fn get(mut self, key: i64) -> i64 {
        if !self.values.contains_key(key) {
            return -1;
        }
        self.touch(key);
        self.values[key]
    }

    fn put(self, key: i64, value: i64) {
        if self.size() >= self.capacity {
            let oldest = self.keys[0];
            self.keys = self.keys.filter(|k| k != oldest);
            self.values.remove(oldest);
        }
        self.touch(key);
        self.values[key] = value;
    }

    fn size(&self) -> i64 { self.keys.len() as i64 }
}

fn main() {
    let mut cache = LruCache::new(2);
    cache.put(1, 10);
    cache.put(2, 20);
    println(cache.get(1));
    cache.put(3, 30);
    println(cache.get(2));
    let last = cache.get(3) + cache.get(1);
    println("{last} {cache.size()}");
}
"#;

const STOCK: &str = r#"class Stock {
    counts: Map<string, i64>,
    names: Vec<string>,
    log: string,

    fn new() -> Self { Self { counts: {}, names: [], log: "" } }
    fn add(self, name: string, n: i64) {
        if !self.counts.contains_key(name) {
            self.names.push(name);
            self.counts[name] = 0;
        }
        self.counts[name] = self.count(name) + n;
        self.log += f"{name}{n} ";
    }
    fn count(self, name: string) -> i64 {
        if self.counts.contains_key(name) { self.counts[name] } else { 0 }
    }
    fn total(self) -> i64 {
        let mut sum = 0;
        for (name, n) in self.counts { sum += n; }
        sum
    }
}

fn main() {
    let mut stock = Stock::new();
    stock.add("pear", 2);
    for name in ["fig", "pear"] { stock.add(name, 3); }
    println("{} {} {}", stock.count("pear"), stock.count("plum"), stock.total());
    println("{stock.names.len()} {stock.log}");
}
"#;

const STACK: &str = r#"class Stack {
    items: Vec<i64>,
    pushes: i64,

    fn new() -> Self { Self { items: [], pushes: 0 } }
    fn push(self, x: i64) { self.items.push(x); self.pushes += 1; }
    fn take(self) -> i64 {
        if self.items.len() == 0 { return 0; }
        self.items.pop().unwrap_or(0)
    }
    fn is_empty(self) -> bool { self.items.len() == 0 }
    fn sum(self) -> i64 {
        let mut total = 0;
        for x in self.items { total += x; }
        total
    }
}

fn fill(stack: own Stack, n: i64) -> Stack {
    for i in 0..n { stack.push(i * i); }
    stack
}

fn main() {
    let mut s = Stack::new();
    for i in 1..=4 { s.push(i); }
    println(s.sum());
    let mut n = 0;
    while !s.is_empty() { n = n * 10 + s.take(); }
    println("{n} {s.take()} {s.pushes}");
    s = fill(s, 4);
    s.take();
    println("{s.sum()} {s.pushes}");
}
"#;

const BUILDER: &str = r#"class Text {
    out: string,
    lines: i64,

    fn new() -> Self { Self { out: "", lines: 0 } }
    fn line(self, text: string) -> Self {
        self.out += text;
        self.out += ";";
        self.lines += 1;
        self
    }
    fn build(self) -> string { self.out }
}

fn main() {
    let mut b = Text::new();
    b.line("a");
    for i in 0..3 { b.line(i.to_string()); }
    b.line("x").line("y");
    b = b.line("z");
    println("{b.build()} {b.lines}");
    let other = Text::new().line("p").line("q");
    println("{other.build()} {other.lines}");
}
"#;

const PARTS: &str = r#"class Counter {
    n: i64,
    fn bump(self, by: i64) { self.n += by; }
    fn next(self) -> i64 { self.n += 1; self.n }
}
class Shop {
    sales: Counter,
    names: string,
    fn sell(self, name: string) {
        self.names += name;
        self.sales.bump(string_len(self.names));
    }
}
struct Point { x: i64, y: i64 }
impl Point {
    fn shift(&mut self, dx: i64) { self.x += dx; }
    fn sum(&self) -> i64 { self.x + self.y }
}

fn main() {
    let mut c = Counter { n: 1 };
    c.bump(4);
    let kept = c;
    c.bump(10);
    let n = 7;
    for i in 0..c.next() { c.bump(1); }
    println("{kept.n} {c.n} {n}");
    let mut shop = Shop { sales: Counter { n: 0 }, names: "" };
    shop.sell("a");
    shop.sell("bc");
    println("{shop.sales.n} {shop.names}");
    let mut p = Point { x: 1, y: 2 };
    let dx = 5;
    p.shift(dx);
    println(p.sum());
}
"#;

#[test]
fn a_cache_changes_under_its_name() {
    // 30 and 10; 2 went when 3 came, as 1 was read last.
    default_prints(LRU, 0, "10\n-1\n40 2\n");
}

#[test]
fn a_map_a_list_and_a_text_change_together() {
    default_prints(STOCK, 0, "5 0 8\n2 pear2 fig3 pear3 \n");
}

#[test]
fn a_stack_changes_in_loops_and_conditions() {
    // 4321, then 0 of an empty one; the squares 0 1 4 9 without the 9.
    default_prints(STACK, 0, "10\n4321 0 4\n5 8\n");
}

#[test]
fn a_method_that_returns_self_chains() {
    default_prints(BUILDER, 0, "a;0;1;2;x;y;z; 7\np;q; 2\n");
}

#[test]
fn a_copy_an_object_in_an_object_and_an_impl_change() {
    // 5 stays in the copy; 15, 16 by `next`, and 16 more.
    default_prints(PARTS, 0, "5 32 7\n4 abc\n8\n");
}

const ARGUMENT_ORDER: &str = r#"record Envelope { shape: Shape }
variant Shape { A { n: i64 }, B { n: i64 } }
class Counter {
    n: i64,
    fn next(self) -> i64 { self.n += 1; self.n }
    fn capture(self, old: Counter, after: i64) { self.n = old.n * 10 + after; }
    fn capture_shape(self, old: Shape, after: i64) {
        let digit = match old { Shape::A { n } => n, Shape::B { n } => n + 4, };
        self.n = digit * 10 + after;
    }
    fn capture_envelope(self, old: Envelope, after: i64) {
        let digit = match old.shape { Shape::A { n } => n, Shape::B { n } => n + 4, };
        self.n = digit * 10 + after;
    }
    fn alias(self, first: int, last: i64) { self.n = first * 10 + last; }
    fn pair(self, t: (i64, i64), last: i64) { self.n = t.0 * 10 + last; }
    fn digits(self, first: i64, last: i64) { self.n = first * 10 + last; }
    fn read(self, items: borrow Vec<i64>, after: i64) { self.n = items[0] * 10 + after; }
}
fn main() {
    let mut c = Counter { n: 1 };
    let mut dst = Counter { n: 0 };
    dst.capture(c, c.next());
    println(dst.n);
    let mut tag = Shape::A { n: 1 };
    dst.capture_shape(tag, { tag = Shape::B { n: 2 }; 2 });
    println(dst.n);
    let mut wrapped = Envelope { shape: tag };
    dst.capture_envelope(wrapped, { wrapped = Envelope { shape: Shape::A { n: 3 } }; 3 });
    println(dst.n);
    let mut x = 4;
    dst.digits(x, { x = 5; x });
    println(dst.n);
    x = 4;
    dst.alias(x, { x = 5; x });
    println(dst.n);
    let mut p: (i64, i64) = (4, 0);
    dst.pair(p, { p.0 = 5; p.0 });
    println(dst.n);
    let items: Vec<i64> = [7];
    dst.read(items, c.next());
    println(dst.n);
    println(items[0]);
}
"#;

#[test]
fn changing_method_copies_earlier_arguments_before_later_side_effects() {
    // The earlier arguments keep 1, A(1), the wrapped B(2) worth 6, and three copies of 4.
    // The borrowed vector stays with its caller, and each next runs once.
    default_prints(ARGUMENT_ORDER, 0, "12\n12\n63\n45\n45\n45\n73\n7\n");
}

#[test]
fn the_canonical_text_is_the_same_program() {
    for source in [LRU, STOCK, STACK, BUILDER, PARTS, ARGUMENT_ORDER] {
        let path = Path::new("members.spx");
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

fn refusals(source: &str) -> Vec<Diagnostic> {
    match parse(source, Path::new("members.spx")) {
        Err(error) => vec![error],
        Ok(program) => verify::verify(&program)
            .into_iter()
            .filter(|item| item.severity.is_error())
            .collect(),
    }
}

/// No form of a lost change runs, and the refusal names what to write.
#[test]
fn a_change_that_would_be_lost_is_refused() {
    let class = "class Bag {
    items: Vec<i64>,
    fn new() -> Self { Self { items: [] } }
    fn put(self, x: i64) { self.items.push(x); }
    fn plus(self, x: i64) -> Self { self.items.push(x); self }
    fn take(self) -> i64 { self.items.push(1); 1 }
    fn size(self) -> i64 { self.items.len() as i64 }
}
class Tick { n: i64, fn up(self) { self.n += 1; } }
";
    for (declarations, body, form) in [
        (
            "",
            "let b = Bag::new(); b.put(1); println(b.size());",
            "let mut b",
        ),
        ("", "Bag::new().put(1);", "let mut value"),
        ("", "println(Bag::new().take());", "let mut value"),
        (
            "",
            "let mut b = Bag::new(); let c = b.plus(1); println(b.size() + c.size());",
            "b.plus(…);",
        ),
        (
            "",
            "let mut bags: Vec<Bag> = [Bag::new()]; for b in bags { b.put(1); } println(bags.len());",
            "for i in 0..list.len()",
        ),
        (
            "fn up(t: Tick) { t.up(); }",
            "let mut t = Tick { n: 0 }; up(t); println(t.n);",
            "let mut changed = t;",
        ),
        (
            "class Deep { n: i64, fn down(self) { self.n -= 1; if self.n > 0 { self.down(); } } }",
            "let mut d = Deep { n: 3 }; d.down(); println(d.n);",
            "as a loop",
        ),
    ] {
        let source = format!("{class}{declarations}\nfn main() {{ {body} }}\n");
        let found = refusals(&source);
        assert!(
            found.iter().any(|row| {
                row.code == "SPX-P106"
                    && row.help.as_deref().is_some_and(|help| help.contains(form))
            }),
            "{source}: {found:?}"
        );
    }
    // The object went into the function, which may have changed it.
    let given = format!(
        "{class}fn grow(b: Bag) {{ b.put(1); }}\nfn main() {{ let mut b = Bag::new(); grow(b); println(b.size()); }}\n"
    );
    assert!(!refusals(&given).is_empty());
}

/// A class with an explicit receiver type that is no owner stays one.
#[test]
fn an_explicit_receiver_is_a_parameter() {
    let source = "class Tick { n: i64, fn up(self: Tick) -> i64 { self.n = self.n + 1; self.n } }
fn main() { let mut t = Tick { n: 0 }; println(t.up()); }
";
    let program = parse(source, Path::new("members.spx")).unwrap();
    assert!(semaprax::hir::resolve(&program).is_err());
}
