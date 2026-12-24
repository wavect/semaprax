//! `v.push(x);` makes room as it goes (#3020): a vector that a list literal
//! built is pushed in a loop with the same result on the interpreter, native
//! C11 and the web package, and the limit of 8192 elements keeps the status
//! of `vec_push`.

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

/// A vector holds at most 8192 elements; the push after the last one fails
/// with the status of `vec_push` and publishes nothing.
#[test]
fn the_push_after_the_limit_keeps_the_status() {
    toolkit_refuses(&limit(8192));
    prints(&limit(8192), 0, "16384 8192\n");
    fails(
        &limit(8193),
        ["vec_push beyond capacity", "semaprax.vec.v1/1"],
        "semaprax.vec.v1 1",
    );
}

/// The function `vec_push` does not make room, and a list literal has none:
/// that push is certain to fail, so `check` refuses it with the form to
/// write. A vector whose element has no reserve is told its declaration.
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
        "    let mut grid: Vec<Vec<i64>> = [];\n    grid.push(vec_of<i64>(1, 2));\n    \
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
                  fn main() -> i64\n{\n    let mut w = W { items: [1, 2], n: 0 };\n    \
                  w.items.push(3);\n    w.n\n}\n";
    let found = errors(source);
    assert_eq!(found[0].code, "SPX-T203", "{found:?}");
    let help = found[0].help.as_deref().unwrap();
    assert!(
        help.contains("`items.push(x);`") && help.contains("`Name { items: items }`"),
        "{help}"
    );
}
