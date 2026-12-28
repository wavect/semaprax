//! `v.push(x);` makes room as it goes (#3020): a vector that a list literal
//! built is pushed in a loop with the same result on the interpreter, native
//! C11 and the web package, far past the 8192 elements that every vector was
//! once held to, and a vector that is full keeps the status of `vec_push`.

use super::{default_fails as fails, default_prints as prints, toolkit_refuses};
use semaprax::{format, parse, verify};
use std::path::Path;

/// Pushes of scalars, texts, a record of scalars and a record with a text,
/// in `for`, `while`, `if`, `else` and `match`, and in a function that takes
/// the vector with `own`.
const LISTS: &str = r#"module lists.t;

permit { process.stdout.write }

@id("lists.counter")
record Counter {
    @id("lists.counter.value")
    value: i64,
}

@id("lists.row")
record Row {
    @id("lists.row.n")
    n: i64,
    @id("lists.row.t")
    t: string,
}

@id("lists.add")
fn add(v: own Vec<string>, x: string) -> Vec<string>
{
    let mut out = v;
    out.push(x);
    out
}

@id("lists.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let mut squares: Vec<i64> = [];
    let mut names: Vec<string> = ["zero"];
    let mut pairs: Vec<Counter> = [];
    let mut rows: Vec<Row> = [];
    let mut reals: Vec<f64> = [1.5];
    for i in 0..40 {
        if i > 1 { squares.push(i * i); } else { squares.push(i); }
        match i % 4 {
            0 => { names.push(string_from_i64(i)); },
            1 => { rows.push(Row { n: i, t: "r" }); },
            _ => { pairs.push(Counter { value: i }); },
        }
        if i == 7 { reals.push(2.5); }
    }
    let mut k = 0;
    while k < 3 {
        names.push(names_tail());
        k += 1;
    }
    let more = add(names, "last b");
    let mut hits = 0;
    for item in more {
        if item.contains("b") { hits += 1; }
    }
    let mut total = 0;
    for i in 0usize..squares.len() {
        total += squares[i];
    }
    for pair in pairs {
        total += pair.value;
    }
    println(string_from_i64(total) + " " + string_from_i64(hits) + " " + string_from_i64(i64_from_usize(more.len() + pairs.len() + rows.len() + reals.len())) + " " + string_from_i64(i64_from_usize(vec_capacity<i64>(squares))));
    0
}

@id("lists.tail")
fn names_tail() -> string
{
    "bcd"
}
"#;

fn limit(count: usize) -> String {
    format!(
        "module lists.limit;\n\npermit {{ process.stdout.write }}\n\n@id(\"lists.main\")\nfn \
         main() -> i64\n    uses {{ process.stdout.write }}\n{{\n    let mut numbers: Vec<i64> \
         = [];\n    let mut words: Vec<string> = [];\n    let mut i = 0;\n    while i < {count} \
         {{\n        numbers.push(i);\n        words.push(\"s\");\n        i += 1;\n    }}\n    \
         println(string_from_i64(i64_from_usize(numbers.len() + words.len())) + \" \" + \
         string_from_i64(i64_from_usize(vec_capacity<i64>(numbers))));\n    0\n}}\n"
    )
}

fn errors(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    verify::verify(&parse(source, Path::new("growing.spx")).unwrap())
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect()
}

fn body(statements: &str) -> String {
    format!("module lists.b;\n\n@id(\"lists.main\")\nfn main() -> i64\n{{\n{statements}\n}}\n")
}

/// 20540 of the squares and 410 of the pairs; four names hold a `b`; 15
/// names, 20 pairs, 10 rows and 2 reals; 40 squares fill room for 63.
#[test]
fn a_push_makes_room_on_every_engine() {
    toolkit_refuses(LISTS);
    prints(LISTS, 0, "20950 4 47 63\n");
    // The explicit form that `fmt` prints is the same program.
    let printed = format::canonical(&parse(LISTS, Path::new("growing.spx")).unwrap());
    assert!(!printed.contains(".push("), "{printed}");
    assert!(
        printed.contains("vec_reserve_exact<i64>(squares, ")
            && printed.contains("vec_reserve_owned<string>(names, ")
            && printed.contains("vec_reserve_exact<Counter>(pairs, ")
            && printed.contains("vec_reserve_owned<Row>(rows, "),
        "{printed}"
    );
    prints(&printed, 0, "20950 4 47 63\n");
}

/// The room goes on doubling after 8192 elements (#3032).
#[test]
fn an_everyday_list_grows_past_8192_elements() {
    prints(&limit(10000), 0, "20000 16383\n");
}

/// A vector of records has room for its fields: 16777216 scalars or 1048576
/// texts over all of them. The room that a push makes follows that limit, so
/// three scalars do not stop at 2048 rows (#3032).
#[test]
fn the_room_of_a_push_follows_the_fields_of_its_record() {
    let source = r#"module lists.p;

permit { process.stdout.write }

@id("lists.point")
record Point {
    @id("lists.point.x")
    x: i64,
    @id("lists.point.y")
    y: i64,
    @id("lists.point.z")
    z: i64,
}

@id("lists.note")
record Note {
    @id("lists.note.a")
    a: string,
    @id("lists.note.b")
    b: string,
}

@id("lists.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let mut points: Vec<Point> = [];
    let mut notes: Vec<Note> = [];
    for i in 0..9000 {
        points.push(Point { x: i, y: i, z: i });
    }
    for i in 0..5 {
        notes.push(Note { a: "a", b: "b" });
    }
    println(string_from_i64(i64_from_usize(points.len())) + " " + string_from_i64(i64_from_usize(notes.len())));
    0
}
"#;
    let printed = format::canonical(&parse(source, Path::new("growing.spx")).unwrap());
    for limit in [
        "< 2796202usize",
        "else { 5592405usize - ",
        "< 262144usize",
        "else { 524288usize - ",
    ] {
        assert!(printed.contains(limit), "{limit}\n{printed}");
    }
    prints(source, 0, "9000 5\n");
}

/// A vector with no room left keeps the status of `vec_push`, and room over
/// the limit that of an allocation, both with their reason on every engine.
#[test]
fn a_full_vector_and_too_much_room_keep_their_statuses() {
    let failing = |statements: &str| {
        format!(
            "module lists.full;\n\npermit {{ process.stdout.write }}\n\n@id(\"lists.main\")\nfn \
             main() -> i64\n    uses {{ process.stdout.write }}\n{{\n{statements}\n    \
             println(string_from_i64(i64_from_usize(v.len())));\n    0\n}}\n"
        )
    };
    fails(
        &failing(
            "    let mut v = vec_with_capacity<i64>(2usize);\n    for i in 0..3 {\n        \
             v = vec_push<i64>(v, i);\n    }",
        ),
        ["vec_push beyond capacity"; 2],
        "semaprax.vec.v1 1",
    );
    for (element, limit) in [("i64", 16777216), ("string", 1048576)] {
        fails(
            &failing(&format!(
                "    let room = {limit}usize + 1usize;\n    let v = \
                 vec_with_capacity<{element}>(room);"
            )),
            ["vector allocation failure"; 2],
            "semaprax.vec.v1 3",
        );
    }
}

/// The function `vec_push` does not make room, and a list literal has none:
/// that push is certain to fail, so `check` refuses it with the form to
/// write.
#[test]
fn a_certain_capacity_failure_is_refused_with_the_form() {
    let found = errors(&body(
        "    let mut v: Vec<i64> = [];\n    v = vec_push<i64>(v, 1);\n    \
         i64_from_usize(vec_len<i64>(v))",
    ));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, "SPX-T281");
    assert!(found[0]
        .message
        .contains("`v` is built from a list literal"));
    assert!(found[0].help.as_deref().unwrap().contains("`v.push(…);`"));

    let found = errors(&body(
        "    let mut grid: Vec<Vec<i64>> = [];\n    \
         grid = vec_push<Vec<i64>>(grid, vec_of<i64>(1, 2));\n    \
         i64_from_usize(vec_len<Vec<i64>>(grid))",
    ));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, "SPX-T281");
    let help = found[0].help.as_deref().unwrap();
    assert!(
        help.contains("`let mut grid: Vec<Vec<i64>> = vec_with_capacity<Vec<i64>>(64usize);`"),
        "{help}"
    );
    // A record may be declared in another file of a project, where the
    // statement does not grow: the help is the declaration, right for both.
    let source = "module lists.r;\n\n@id(\"lists.p\")\nrecord P {\n    @id(\"lists.p.x\")\n    \
                  x: i64,\n}\n\n@id(\"lists.main\")\nfn main() -> i64\n{\n    let mut ps: Vec<P> \
                  = [];\n    ps = vec_push<P>(ps, P { x: 1 });\n    \
                  i64_from_usize(vec_len<P>(ps))\n}\n";
    let found = errors(source);
    assert_eq!(found.len(), 1, "{found:?}");
    let help = found[0].help.as_deref().unwrap();
    assert!(
        help.contains("`let mut ps: Vec<P> = vec_with_capacity<P>(64usize);`")
            && !help.contains("makes room"),
        "{help}"
    );
    // The declaration of the help, and a vector that was given room.
    for accepted in [
        "    let mut grid: Vec<Vec<i64>> = vec_with_capacity<Vec<i64>>(64usize);\n    \
         grid.push(vec_of<i64>(1, 2));\n    i64_from_usize(vec_len<Vec<i64>>(grid))",
        "    let mut v: Vec<i64> = [];\n    v = vec_reserve_exact<i64>(v, 1usize);\n    \
         v = vec_push<i64>(v, 1);\n    i64_from_usize(vec_len<i64>(v))",
        "    let mut v: Vec<string> = [];\n    v.push(\"a\");\n    \
         i64_from_usize(vec_len<string>(v))",
    ] {
        assert_eq!(errors(&body(accepted)).len(), 0, "{accepted}");
    }
}

/// A push onto an immutable vector is refused once, and a vector field of a
/// record is told to build the vector in a name first.
#[test]
fn a_push_that_cannot_be_written_is_refused_once() {
    let found = errors(&body("    let fixed = [1];\n    fixed.push(2);\n    0"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, "SPX-U101");

    let source =
        "module lists.f;\n\n@id(\"lists.w\")\nrecord W {\n    @id(\"lists.w.items\")\n    \
                  items: Vec<i64>,\n    @id(\"lists.w.n\")\n    n: i64,\n}\n\n@id(\"lists.main\")\n\
                  fn main() -> i64\n{\n    let w = W { items: [1, 2], n: 0 };\n    \
                  w.items.push(3);\n    w.n\n}\n";
    let found = errors(source);
    assert_eq!(found[0].code, "SPX-T203", "{found:?}");
    let help = found[0].help.as_deref().unwrap();
    assert!(
        help.contains("`items.push(x);`") && help.contains("W { items: items, n: w.n }"),
        "{help}"
    );
}

/// The same certain failure without a `let mut`: the literal itself, an
/// immutable name, and a function that always pushes onto what it is given.
#[test]
fn a_push_onto_a_literal_is_refused_through_names_and_calls() {
    let module = |declarations: &str, body: &str| {
        format!(
            "module lists.r;\n\n{declarations}@id(\"lists.main\")\nfn main() -> i64\n{{\n{body}\n    \
             i64_from_usize(vec_len<i64>(v))\n}}\n"
        )
    };
    let add = "@id(\"lists.add\")\nfn add(items: own Vec<i64>, x: i64) -> Vec<i64>\n{\n    \
               let more = x + 1;\n    vec_push<i64>(items, more)\n}\n";
    let twice = "@id(\"lists.twice\")\nfn twice(items: own Vec<i64>) -> Vec<i64>\n{\n    \
                 add(add(items, 1), 2)\n}\n";
    let maybe = "@id(\"lists.maybe\")\nfn maybe(items: own Vec<i64>, x: i64) -> Vec<i64>\n{\n    \
                 if x > 0 { vec_push<i64>(items, x) } else { items }\n}\n";
    let both = format!("{add}{twice}");
    for (declarations, body, callee) in [
        ("", "    let v = vec_push<i64>([1], 2);", "vec_push"),
        (
            "",
            "    let none: Vec<i64> = [];\n    let v = vec_push<i64>(none, 2);",
            "vec_push",
        ),
        (add, "    let v = add([1, 2], 3);", "add"),
        (
            add,
            "    let none: Vec<i64> = [];\n    let v = add(none, 3);",
            "add",
        ),
        (
            add,
            "    let mut v: Vec<i64> = [];\n    v = add(v, 3);",
            "add",
        ),
        (&both, "    let v = twice([1, 2]);", "twice"),
    ] {
        let found = errors(&module(declarations, body));
        assert_eq!(found.len(), 1, "{found:?}\n{body}");
        assert_eq!(found[0].code, "SPX-T281");
        assert!(
            found[0].message.contains(&format!("this `{callee}` fails")),
            "{found:?}"
        );
        assert!(found[0].help.as_deref().unwrap().contains(".push("));
    }
    // Room that was given, a push on one path, and a name bound twice.
    for (declarations, body) in [
        (add, "    let v = add(vec_with_capacity<i64>(1usize), 3);"),
        (
            add,
            "    let none: Vec<i64> = [];\n    let room = vec_reserve_exact<i64>(none, 1usize);\n    let v = add(room, 3);",
        ),
        (maybe, "    let v = maybe([1, 2], 0);"),
        (
            "",
            "    let mut v: Vec<i64> = [1];\n    v = vec_clear<i64>(v);\n    v = vec_push<i64>(v, 2);",
        ),
        ("", "    let mut v: Vec<i64> = [1];\n    v.push(2);"),
    ] {
        let source = module(declarations, body);
        assert!(errors(&source).is_empty(), "{:?}\n{source}", errors(&source));
    }
}

/// A value read from the list or the map that takes it is read first.
#[test]
fn a_push_reads_the_list_that_it_changes() {
    prints(
        "record Row { n: i64, s: string }
record Shop { items: Vec<i64>, n: i64 }
fn grown(v: Vec<i64>) -> i64 { v.push(v[0] + v.len() as i64); v[v.len() - 1] }
fn show(shop: own Shop) -> i64 { shop.items.push(shop.items[1] - shop.n); shop.items[2] }
fn main() {
    let mut fib = [1, 1];
    for i in 2..8 { fib.push(fib[i - 1] + fib[i - 2]); }
    fib.push(fib[0]);
    fib.push(fib[7] * 2);
    println(fib);
    let mut names = [\"a\", \"b\"];
    names.push(names[0]);
    names.push(names[1] + names[2]);
    println(names.join(\" \"));
    let mut rows = [Row { n: 1, s: \"x\" }];
    rows.push(rows[0]);
    rows.push(Row { n: rows[1].n + 1, s: rows[0].s + \"y\" });
    println(\"{} {}\", rows[2].n, rows[2].s);
    let mut m = {\"a\": 1};
    m.insert(\"b\", m[\"a\"] + 1);
    println(m[\"b\"]);
    println(\"{} {}\", grown([4, 5]), show(Shop { items: [7, 8], n: 2 }));
}
",
        0,
        "[1, 1, 2, 3, 5, 8, 13, 21, 1, 42]\na b a ba\n2 xy\n2\n6 6\n",
    );
}

#[test]
fn insert_evaluates_the_key_once_before_reading_the_map() {
    // The effectful key runs before the value. A simple key also needs a
    // snapshot when the value changes it. Generated names must avoid _if1.
    let source = r#"module lists.order;
permit { process.stdout.write }
@id("order.mark")
fn mark(n: i64) -> i64 uses { process.stdout.write } {
    println("mark {}", n);
    n
}
@id("order.main")
fn main() -> i64 uses { process.stdout.write } {
    let _if1 = 10;
    let mut m: Map<i64, i64> = map_new(8usize);
    m.insert(1, _if1);
    m.insert(mark(2), mark(m[1] + 1));
    let mut key = 3;
    m.insert(key, if true { key = 9; m[2] + 1 } else { 0 });
    let mut v: Vec<i64> = [2];
    v.push(v[0] + _if1);
    println("{} {} {} {} {}", _if1, m[2], m[3], key, v[1]);
    0
}
"#;
    let path = Path::new("order.spx");
    let program = semaprax::check(source, path).unwrap();
    let canonical = format::canonical(&program);
    let parsed = semaprax::check(&canonical, path).unwrap();
    assert_eq!(format::canonical(&parsed), canonical);
    let graph = semaprax::graph::to_json(&program).unwrap();
    semaprax::graph::verify_json(&program, &graph).unwrap();
    assert_eq!(graph, semaprax::graph::to_json(&parsed).unwrap());
    prints(source, 0, "mark 2\nmark 11\n10 11 12 9 12\n");
}

#[test]
fn push_cannot_reuse_a_list_moved_to_its_operand() {
    let source = r#"module lists.moves;
@id("lists.take") fn take(v: own Vec<i64>) -> i64 { v[0] }
@id("lists.main") fn main() -> i64 {
    let mut v: Vec<i64> = [1];
    v.push(take(v));
    0
}
"#;
    let found = errors(source);
    assert!(found.iter().any(|d| d.code == "SPX-O101"), "{found:?}");
}

/// #3081. Exercise both arms with observable mutations. The saved programs
/// included empty loops and uncalled functions, which hid the changed values.
#[test]
fn branch_updates_keep_rows_and_nested_lists_live() {
    let source = r#"record Row { n: i64, name: string }
record Inner { tags: Vec<i64> }
record Shop { n: i64, rows: Vec<Row>, inner: Inner }
variant Shape { Box { w: i64, h: i64 }, Dot }

fn show(v: Vec<i64>) {
    println("{} {}", v, if v[1] != 1 { v[0] *= 2; 1 } else { 1 });
    println(v[0]);
}
fn change(s: own Shop, k: i64, choice: Option<i64>) {
    s.n = if k > 0 {
        s.rows[1].n += 1;
        match choice {
            Some(n) => { s.rows[0].n -= 1; n },
            None => 5,
        }
    } else { 1 };
    for i in (1..3).rev() {
        if s.inner.tags.contains(i) { s.inner.tags[0] += 1; }
    }
    let code = match k { 1 | 3 => 7, 1..=4 => 8, _ => 9, };
    println("{} {} {} {} {}", s.n, s.rows[0].n, s.rows[1].n, s.inner.tags[0], code);
}
fn item(v: Vec<i64>, shape: Shape) {
    let row = [3, 1, match shape {
        Shape::Box { w, h } => {
            v[2] += 1;
            if w == 0 { h } else { v[1] += 1; w }
        },
        Shape::Dot => 1,
    }];
    println("{} {} {}", row[2], v[1], v[2]);
}
fn shop() -> Shop {
    Shop { n: 0, rows: [Row { n: 2, name: "a" }, Row { n: 5, name: "b" }],
           inner: Inner { tags: [0, 1, 2] } }
}
fn main() {
    show([1, 2]);
    change(shop(), 3, Some(4));
    change(shop(), 2, None);
    item([0, 1, 2], Shape::Box { w: 6, h: 7 });
    item([0, 1, 2], Shape::Box { w: 0, h: 7 });
}
"#;
    prints(
        source,
        0,
        "[1, 2] 1\n2\n4 1 6 2 7\n5 2 6 2 8\n6 2 3\n7 1 3\n",
    );
}
