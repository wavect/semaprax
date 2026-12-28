//! Issue #2853: whole-value reassignment of `let mut` locals whose type is a
//! Copy record or a Copy variant with only Copy scalar fields. The
//! interpreter, native C11 at O0/O2 and Core Wasm must agree on every shape.

use super::read_order::{all_backends, checked, Expected};
use std::path::Path;

use semaprax::{format, graph, parse, verify};

/// The issue's two programs: a state machine and an accumulator record, each
/// replaced in straight-line code and in a `while` body.
const ISSUE: &str = r#"
module reassign.issue;

@id("issue.state")
variant State {
    @id("issue.state.idle")
    Idle,
    @id("issue.state.running")
    Running {
        @id("issue.state.running.ticks")
        ticks: i64,
    },
    @id("issue.state.done")
    Done {
        @id("issue.state.done.total")
        total: i64,
        @id("issue.state.done.clean")
        clean: bool,
    },
}

@id("issue.v")
record V {
    @id("issue.v.x")
    x: i64,
    @id("issue.v.y")
    y: i64,
}

@id("issue.step")
fn step(state: State) -> State {
    match state {
        State::Idle {} => State::Running { ticks: 1 },
        State::Running { ticks: ticks } => if ticks < 5 {
            State::Running { ticks: ticks + 1 }
        } else {
            State::Done { total: ticks, clean: true }
        },
        State::Done { total: total, clean: clean } => State::Done { total: total, clean: clean },
    }
}

@id("issue.score")
fn score(state: State) -> i64 {
    match state {
        State::Idle {} => 100,
        State::Running { ticks: ticks } => ticks * 10,
        State::Done { total: total, clean: clean } => if clean { total } else { 0 - total },
    }
}

@id("issue.add")
fn add(left: V, right: V) -> V { V { x: left.x + right.x, y: left.y + right.y } }

@id("issue.main")
fn main() -> i64 {
    let mut s = State::Idle {};
    s = step(s);
    s = step(s);
    let straight = score(s);
    let mut steps = 0;
    while steps < 8 {
        s = step(s);
        steps = steps + 1;
        0
    }
    let mut acc = V { x: 0, y: 0 };
    acc = add(acc, V { x: 1, y: 2 });
    let mut i = 0;
    while i < 10 {
        acc = add(acc, V { x: i, y: 0 - i });
        acc = V { x: acc.y, y: acc.x };
        i = i + 1;
        0
    }
    straight * 1000000 + score(s) * 10000 + acc.x * 100 + acc.y
}
"#;

#[test]
fn state_machines_and_accumulator_records_agree_on_every_backend() {
    // V after ten add-then-swap rounds, computed independently.
    let (mut x, mut y) = (1i64, 2i64);
    for i in 0..10 {
        (x, y) = (y - i, x + i);
    }
    all_backends(
        ISSUE,
        "issue.main",
        Expected::Value(20 * 1_000_000 + 5 * 10_000 + x * 100 + y),
    );
}

const DECLARATIONS: &str = r#"
module reassign.shapes;

@id("shape.p")
record P {
    @id("shape.p.x")
    x: i64,
    @id("shape.p.y")
    y: i64,
}

@id("shape.wide")
record Wide {
    @id("shape.wide.a")
    a: i64,
    @id("shape.wide.b")
    b: i32,
    @id("shape.wide.c")
    c: u8,
    @id("shape.wide.d")
    d: usize,
    @id("shape.wide.e")
    e: char,
    @id("shape.wide.f")
    f: f32,
    @id("shape.wide.g")
    g: f64,
    @id("shape.wide.h")
    h: bool,
    @id("shape.wide.i")
    i: i64,
    @id("shape.wide.j")
    j: i64,
}

@id("shape.pair")
record Pair<T> {
    @id("shape.pair.a")
    a: T,
    @id("shape.pair.b")
    b: T,
}

@id("shape.range")
record Range {
    @id("shape.range.lo")
    lo: i64,
    @id("shape.range.hi")
    hi: i64,
}
    requires lo <= hi

@id("shape.light")
variant Light {
    @id("shape.light.red")
    Red,
    @id("shape.light.green")
    Green,
}

@id("shape.cell")
variant Cell {
    @id("shape.cell.empty")
    Empty,
    @id("shape.cell.full")
    Full {
        @id("shape.cell.full.n")
        n: i64,
    },
}

@id("shape.px")
fn px(p: P, ignored: i64) -> i64 { p.x }

@id("shape.count")
fn count(cell: Cell, ignored: i64) -> i64 { match cell { Cell::Empty {} => 0, Cell::Full { n: n } => n, } }

@id("shape.sum")
fn sum(left: P, right: P) -> i64 { left.x * 10 + right.x }
"#;

/// `(name, body, expected)`; each body is the whole body of `main`.
const SHAPES: &[(&str, &str, i64)] = &[
    (
        "with update and self assignment",
        "let mut p = P { x: 1, y: 2 }; p = p with { x: 3 }; p = p; p.x * 10 + p.y",
        32,
    ),
    (
        "swapped fields read the old value",
        "let mut p = P { x: 1, y: 2 }; p = P { x: p.y, y: p.x }; p.x * 10 + p.y",
        21,
    ),
    (
        "an earlier copy keeps the old value",
        "let mut p = P { x: 1, y: 2 }; let old = p; p = P { x: 7, y: 8 }; old.x * 10 + p.x",
        17,
    ),
    (
        "assigning another binding copies it",
        "let mut p = P { x: 1, y: 2 }; let mut q = P { x: 3, y: 4 }; p = q; q = P { x: 9, y: 9 }; p.x * 10 + q.x",
        39,
    ),
    (
        "field and whole assignment mix",
        "let mut p = P { x: 1, y: 2 }; p.x = 5; p = P { x: p.x + 1, y: 0 }; p.y = p.x; p.x * 10 + p.y",
        66,
    ),
    (
        "branch and match results are assignable",
        "let mut p = P { x: 1, y: 2 }; p = if p.x == 1 { P { x: 4, y: 0 } } else { p }; let mut c = Cell::Empty {}; c = match c { Cell::Empty {} => Cell::Full { n: 6 }, Cell::Full { n: n } => Cell::Empty {}, }; p.x * 10 + count(c, 0)",
        46,
    ),
    (
        "assignment inside a branch reaches the outer binding",
        "let mut c = Cell::Empty {}; let r = if true { c = Cell::Full { n: 3 }; 1 } else { 2 }; r * 10 + count(c, 0)",
        13,
    ),
    (
        "an earlier record field read is a snapshot",
        "let mut p = P { x: 1, y: 2 }; p.x + { p = P { x: 40, y: 0 }; p.x }",
        41,
    ),
    (
        "an earlier record argument is a snapshot",
        "let mut p = P { x: 1, y: 2 }; px(p, { p = P { x: 40, y: 0 }; 0 }) * 100 + sum(p, { p = P { x: 5, y: 0 }; p })",
        505,
    ),
    (
        "an earlier variant argument is a snapshot",
        "let mut c = Cell::Full { n: 1 }; count(c, { c = Cell::Full { n: 40 }; 0 }) * 100 + count(c, 0)",
        140,
    ),
    (
        "a match arm keeps its payload after replacing the scrutinee",
        "let mut c = Cell::Full { n: 7 }; let r = match c { Cell::Empty {} => 0, Cell::Full { n: n } => { c = Cell::Full { n: 90 }; n }, }; r * 100 + count(c, 0)",
        790,
    ),
    (
        "a record pattern keeps its fields after replacing the scrutinee",
        "let mut p = P { x: 7, y: 8 }; let r = match p { P { x: a, y: b } => { p = P { x: 1, y: 1 }; a * 10 + b }, }; r * 10 + p.x",
        781,
    ),
    (
        "payload-free variants compare after replacement",
        "let mut l = Light::Red {}; let before = l == { l = Light::Green {}; Light::Red {} }; if before && l == Light::Green {} { 1 } else { 0 }",
        1,
    ),
    (
        "every scalar field type is replaced",
        "let mut w = Wide { a: 1, b: 2i32, c: 3u8, d: 4usize, e: 'a', f: 1.5f32, g: 2.5f64, h: false, i: 5, j: 6 }; w = Wide { a: 10, b: 20i32, c: 30u8, d: 40usize, e: 'z', f: 3.5f32, g: 4.5f64, h: true, i: 50, j: 60 }; if w.b == 20i32 && w.c == 30u8 && w.d == 40usize && w.e == 'z' && w.f == 3.5f32 && w.g == 4.5f64 && w.h { w.a + w.i + w.j } else { 0 }",
        120,
    ),
    (
        "generic instances",
        "let mut b = Pair<i64> { a: 1, b: 2 }; b = Pair<i64> { a: b.b, b: b.a }; let mut o = Option<i64>::None {}; o = Option<i64>::Some { value: 5 }; let v = match o { Option::Some { value: value } => value, Option::None {} => 0, }; b.a * 100 + b.b * 10 + v",
        215,
    ),
    (
        "nested loops",
        "let mut p = P { x: 0, y: 0 }; let mut i = 0; while i < 3 { let mut j = 0; i = i + 1; while j < 3 { p = P { x: p.x + 1, y: p.y + i }; j = j + 1; 0 } 0 } p.x * 100 + p.y",
        918,
    ),
    (
        "break and continue",
        "let mut p = P { x: 0, y: 0 }; let mut i = 0; while i < 6 { i = i + 1; if i == 2 { continue; } else { 0 }; if i == 5 { break; } else { 0 }; p = P { x: p.x + 1, y: p.y + i }; 0 } p.x * 100 + p.y",
        308,
    ),
    (
        "record invariants are checked before each store",
        "let mut r = Range { lo: 0, hi: 3 }; while r.lo < 3 { r = Range { lo: r.lo + 1, hi: r.hi }; 0 } r.lo",
        3,
    ),
    (
        "a body-local variant is replaced in each iteration",
        "let mut total = 0; let mut i = 0; while i < 4 { let mut c = Cell::Empty {}; if i > 1 { c = Cell::Full { n: i }; 0 } else { 0 }; total = total * 10 + count(c, 0); i = i + 1; 0 } total",
        23,
    ),
    (
        "zero iterations keep the initial value",
        "let mut p = P { x: 4, y: 2 }; while p.x < 0 { p = P { x: 0, y: 0 }; 0 } p.x * 10 + p.y",
        42,
    ),
];

#[test]
fn every_admitted_shape_agrees_on_every_backend() {
    for (name, body, expected) in SHAPES {
        println!("shape: {name}");
        let source =
            format!("{DECLARATIONS}\n@id(\"shape.main\")\nfn main() -> i64 {{ {body} }}\n");
        all_backends(&source, "shape.main", Expected::Value(*expected));
    }
}

#[test]
fn a_failing_assigned_value_selects_its_status_on_every_backend() {
    let source = format!(
        "{DECLARATIONS}\n@id(\"shape.main\")\nfn main() -> i64 {{ let mut p = P {{ x: 9223372036854775806, y: 0 }}; let mut i = 0; while i < 3 {{ p = P {{ x: p.x + 1, y: i }}; i = i + 1; 0 }} p.y }}\n"
    );
    all_backends(&source, "shape.main", Expected::AdditionOverflow);
}

#[test]
fn aggregate_assignment_keeps_the_ordinary_projections() {
    let program = checked(ISSUE);
    let canonical = format::canonical(&program);
    assert!(canonical.contains("s = step(s);"), "{canonical}");
    assert!(
        canonical.contains("acc = V { x: acc.y, y: acc.x };"),
        "{canonical}"
    );
    let reparsed = parse(&canonical, Path::new("canonical.spx")).unwrap();
    assert_eq!(graph::revision(&program), graph::revision(&reparsed));
    let json = graph::to_json(&program).unwrap();
    assert_eq!(json, graph::to_json(&reparsed).unwrap());
    assert!(json.contains("\"kind\":\"assign\""));
    // Copy aggregates own nothing, so no plan may finalize anything.
    let resolved = semaprax::hir::resolve(&program).unwrap();
    for function in &resolved.functions {
        assert!(function.cleanup_plan.slots.is_empty(), "{}", function.name);
    }
}

/// Issue #3003: a class whose fields, inherited ones included, are all Copy
/// scalars is replaced like a Copy record.
const CLASSES: &str = r#"
module reassign.classes;

@id("c.counter")
class Counter {
    @id("c.counter.value")
    value: i64,

    @id("c.counter.bumped")
    fn bumped(self, amount: i64) -> Counter
    {
        Counter { value: self.value + amount }
    }
}

@id("c.base")
class Base { @id("c.base.x") x: i64, }

@id("c.derived")
class Derived : Base { @id("c.derived.y") y: i64, }

@id("c.only")
class Only : Base { }

@id("c.main")
fn main() -> i64
{
    let mut counter = Counter { value: 1 };
    let before = counter;
    counter = counter.bumped(2);
    let mut d = Derived { x: 1, y: 2 };
    d = Derived { x: d.y, y: d.x };
    let mut o = Only { x: 7 };
    o = Only { x: o.x + 1 };
    counter.value * 1000 + before.value * 100 + d.x * 10 + d.y + o.x
}
"#;

#[test]
fn a_copy_class_is_reassigned_on_every_backend() {
    all_backends(CLASSES, "c.main", Expected::Value(3129));
    let program = checked(CLASSES);
    let canonical = format::canonical(&program);
    assert!(
        canonical.contains("counter = counter.bumped(2);"),
        "{canonical}"
    );
    let reparsed = parse(&canonical, Path::new("canonical.spx")).unwrap();
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&reparsed).unwrap()
    );
    let resolved = semaprax::hir::resolve(&program).unwrap();
    for function in &resolved.functions {
        assert!(function.cleanup_plan.slots.is_empty(), "{}", function.name);
    }
}

/// Issue #3018: a loop body builds, reads, passes and replaces such a class
/// like a flat Copy record.
const CLASS_LOOPS: &str = r#"
module reassign.class_loops;

@id("l.counter")
class Counter {
    @id("l.counter.value")
    value: i64,

    @id("l.counter.bumped")
    fn bumped(self, amount: i64) -> Counter
    {
        Counter { value: self.value + amount }
    }
}

@id("l.step")
fn step(c: Counter) -> Counter
{
    Counter { value: c.value + 1 }
}

@id("l.main")
fn main() -> i64
{
    let mut c = Counter { value: 1 };
    let mut i = 0;
    while i < 3 {
        c = c.bumped(2);
        c = Counter { value: c.value + 10 };
        c = step(c);
        c.value = c.value + 100;
        i = i + 1;
        0
    }
    c.value
}
"#;

#[test]
fn a_copy_class_is_built_and_replaced_in_a_loop_on_every_backend() {
    all_backends(CLASS_LOOPS, "l.main", Expected::Value(340));
}

/// `Option` and `Result` carry a record or a class of scalars and texts only
/// (`printing_web::remainders` runs those); the refusal of any other names the
/// declared variant that does.
#[test]
fn a_record_or_class_in_a_prelude_outcome_names_the_declared_variant() {
    for (kind, result) in [
        ("record", "Result<Thing, i64>"),
        ("class", "Result<Thing, i64>"),
        ("class", "Option<Thing>"),
    ] {
        let source = format!(
            "module t; @id(\"t.part\") record Part {{ @id(\"t.part.n\") n: i64, }} @id(\"t.thing\") {kind} Thing {{ @id(\"t.thing.x\") x: Part, }} @id(\"t.keep\") fn keep(v: {result}) -> i64 {{ 0 }} @id(\"t.main\") fn main() -> i64 {{ 0 }}"
        );
        let program = parse(&source, Path::new("payload.spx")).unwrap();
        let report = verify::verify(&program);
        let refusal = report
            .iter()
            .find(|item| item.code == "SPX-T223")
            .unwrap_or_else(|| panic!("{kind} {result}: {report:?}"));
        let help = refusal.help.as_deref().unwrap_or_default();
        assert!(help.contains(&format!("the {kind} `Thing`")), "{help}");
        assert!(help.contains("declare a variant"), "{help}");
    }
}

#[test]
fn owned_borrowed_class_nested_and_immutable_targets_stay_refused() {
    const EXTRA: &str = r#"
@id("no.owned") record Owned { @id("no.owned.b") b: Bytes, @id("no.owned.n") n: usize, }
@id("no.text") record Text { @id("no.text.s") s: string, }
@id("no.outer") record Outer { @id("no.outer.p") p: P, }
@id("no.array") record Row { @id("no.array.b") b: [u8; 2], }
@id("no.maybe") variant Maybe { @id("no.maybe.none") None, @id("no.maybe.some") Some { @id("no.maybe.some.p") p: P, }, }
@id("no.class") class Counter { @id("no.class.n") n: i64, }
@id("no.wide") class Wide : Counter { @id("no.wide.m") m: i64, }
@id("no.holder") class Holder { @id("no.holder.p") p: P, }
"#;
    for (name, body, code) in [
        (
            "owned record",
            "let mut o = Owned { b: bytes_zeroed(1usize), n: 1usize }; o = Owned { b: bytes_zeroed(2usize), n: 2usize }; 0",
            "SPX-U105",
        ),
        (
            "string record",
            // In the block of its `let` it has a new name (`parser/field_changes.rs`).
            "let mut t = Text { s: \"a\" }; if 1 > 0 { t = Text { s: \"b\" }; } string_len(t.s)",
            "SPX-U105",
        ),
        (
            "nested record",
            "let mut o = Outer { p: P { x: 1, y: 2 } }; o = Outer { p: P { x: 3, y: 4 } }; 0",
            "SPX-U105",
        ),
        (
            "array field",
            "let mut r = Row { b: [1u8, 2u8] }; r = Row { b: [3u8, 4u8] }; 0",
            "SPX-U105",
        ),
        (
            "record payload",
            "let mut m = Maybe::None {}; m = Maybe::Some { p: P { x: 1, y: 2 } }; 0",
            "SPX-U105",
        ),
        (
            "class holding a record",
            "let mut h = Holder { p: P { x: 1, y: 2 } }; h = Holder { p: P { x: 3, y: 4 } }; 0",
            "SPX-U105",
        ),
        (
            "class of another type",
            "let mut c = Counter { n: 1 }; c = Wide { n: 2, m: 3 }; 0",
            "SPX-U102",
        ),
        (
            "owned generic payload",
            "let mut o = Option<string>::None {}; o = Option<string>::Some { value: \"a\" }; 0",
            "SPX-U105",
        ),
        (
            "update of another vector",
            "let mut v = vec_with_capacity<i64>(1usize); let w = vec_with_capacity<i64>(2usize); v = vec_push<i64>(w, 1); 0",
            "SPX-U105",
        ),
        (
            "borrowed view",
            "let raw = [1u8]; let mut view = array_as_slice(raw); view = array_as_slice(raw); 0",
            "SPX-U105",
        ),
        (
            "immutable record",
            "let p = P { x: 1, y: 2 }; p = P { x: 3, y: 4 }; 0",
            "SPX-U101",
        ),
        (
            "another nominal type",
            "let mut p = P { x: 1, y: 2 }; p = Cell::Empty {}; 0",
            "SPX-U102",
        ),
        (
            "another generic instance",
            "let mut o = Option<i64>::None {}; o = Option<bool>::None {}; 0",
            "SPX-U102",
        ),
    ] {
        let source = format!(
            "{DECLARATIONS}{EXTRA}\n@id(\"shape.main\")\nfn main() -> i64 {{ {body} }}\n"
        );
        let program = parse(&source, Path::new("refused.spx")).unwrap();
        let report = verify::verify(&program);
        assert!(
            report.iter().any(|item| item.code == code),
            "{name}: expected {code}, got {report:?}"
        );
        if code == "SPX-U105" {
            let refusal = report.iter().find(|item| item.code == code).unwrap();
            assert!(
                refusal
                    .message
                    .contains("records, classes or variants whose every field is a Copy scalar"),
                "{name}: {}",
                refusal.message
            );
        }
        assert!(semaprax::hir::resolve(&program).is_err(), "{name}");
    }
    // Parameters stay immutable even when their type is reassignable.
    let source = format!(
        "{DECLARATIONS}\n@id(\"shape.reset\")\nfn reset(p: P) -> i64 {{ p = P {{ x: 0, y: 0 }}; p.x }}\n@id(\"shape.main\")\nfn main() -> i64 {{ 0 }}\n"
    );
    let program = parse(&source, Path::new("parameter.spx")).unwrap();
    assert!(verify::verify(&program)
        .iter()
        .any(|item| item.code == "SPX-U101"));
}
