//! Lists, records and tuples whose types the values show, records without `@id`
//! in a vector, and an `Option` with a fallback, on the interpreter, native C11
//! and the default web package (#3036).

use super::default_prints;
use semaprax::{format, formatted, parse, verify};
use std::path::Path;

const SOURCE: &str = r#"module app.rows;

permit { process.stdout.write }

record City { name: string, people: i64 }

record Box { label: i64, sizes: Vec<i64> }

fn first(text: borrow str) -> Option<i64>
{
    if str_len_bytes(text) > 2 { Some(str_len_bytes(text)) } else { None }
}

@id("app.rows.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let cities = [City("Graz", 292), City("Wien", 1982), City("Linz", 210)];
    let ranked = vec_sort_by(cities, "people:desc,name:asc");
    for city in ranked { println("{} {}", city.name, city.people); }
    let box = Box(7, [1, 2]);
    println("{}", box.label);
    let weights = [0.5, 1.5];
    let grid = [[1.5, 2.5], [3.5, 4.5]];
    let marks = ['a', 'b'];
    let on = [true, false];
    println("{:.1} {:.1} {} {}", weights[1], grid[1][0], marks[1], on[0]);
    let text = "4 x -7";
    let mut sum = 0;
    for word in text.split(" ") { sum += string_to_i64(word).unwrap_or(100); }
    println("{} {}", sum, first("ab").unwrap_or(-1));
    let half = string_to_f64("0.5").unwrap_or(0.0);
    println("{:.2}", half);
    let pairs = [("a", 1), ("b", 2)];
    for (name, count) in pairs { println("{}={}", name, count); }
    let steps = [(0, 1, 30), (1, 2, 60)];
    for (from, _, amount) in steps { sum += from * amount; }
    let (from, to, amount) = steps[1];
    println("{} {}", sum, from + to + amount + i64_from_usize(vec_len(steps)));
    0
}
"#;

fn canonical(source: &str) -> String {
    let path = Path::new("rows.spx");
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

fn refused(source: &str) -> (&'static str, String) {
    let path = Path::new("rows.spx");
    let found = match parse(source, path) {
        Err(error) => error,
        Ok(program) => verify::verify(&program)
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| panic!("{source}")),
    };
    (found.code, found.to_string())
}

#[test]
fn values_show_the_types_of_lists_records_and_tuples() {
    let text = canonical(SOURCE);
    for form in [
        "@id(\"app.rows.City\")\nrecord City {\n    @id(\"app.rows.City.name\")\n    name: string,",
        "@id(\"app.rows.Box.sizes\")",
        "vec_of<City>(City { name: \"Graz\", people: 292 }",
        "vec_sort_by<City>(cities, \"people:desc,name:asc\")",
        "vec_of<f64>(0.5, 1.5)",
        "vec_of<Vec<f64>>(vec_of<f64>(1.5, 2.5)",
        "vec_of<char>('a', 'b')",
        "vec_of<bool>(true, false)",
        "Option::None {} => 100",
        "Option::None {} => -1",
        "vec_len<TupleI64I64I64>(steps)",
    ] {
        assert!(text.contains(form), "{form}\n{text}");
    }
    default_prints(
        SOURCE,
        0,
        "Wien 1982\nGraz 292\nLinz 210\n7\n1.5 3.5 b true\n97 -1\n0.50\na=1\nb=2\n157 65\n",
    );
    // `fmt` writes the identities, so a later rename keeps them.
    let printed = formatted(SOURCE, Path::new("rows.spx")).unwrap();
    assert!(printed.contains("@id(\"app.rows.City.name\")"), "{printed}");
}

/// A record outside a vector keeps its automatic identity, and a file that
/// writes one identity on a type is told which others are missing.
#[test]
fn only_a_file_without_identities_gets_them() {
    let main = "@id(\"m.main\")\nfn main() -> i64\n{\n    BODY\n    0\n}\n";
    let source =
        |types: &str, body: &str| format!("module m;\n{types}\n{}", main.replace("BODY", body));
    let alone = source("record P { x: i64 }", "let p = P(4); p.x;");
    assert!(!canonical(&alone).contains("@id(\"m.P\")"));
    let row = "let v: Vec<P> = [P { x: 4 }];";
    assert!(canonical(&source("record P { x: i64 }", row)).contains("@id(\"m.P\")"));
    for types in [
        "record P { x: i64 }\n@id(\"m.q\")\nrecord Q { x: i64 }",
        "record P { @id(\"m.x\") x: i64 }",
    ] {
        assert_eq!(refused(&source(types, row)).0, "SPX-T281", "{types}");
    }
    let (code, text) = refused(&source("record P { x: i64, y: i64 }", "let p = P(1); p.x;"));
    assert_eq!(code, "SPX-P106");
    assert!(text.contains("`P(x, y)`"), "{text}");
    // A record with an identity and none on its fields gives them theirs where a
    // call names one; a field that writes its own says so for every other.
    let sorted = "let v = [P(4, 5)];\n    let w = vec_sort_by(v, \"x:desc\"); w[0].y;";
    let text = canonical(&source("@id(\"m.q\")\nrecord P { x: i64, y: i64 }", sorted));
    assert!(
        text.contains("@id(\"m.q.x\")") && text.contains("@id(\"m.q.y\")"),
        "{text}"
    );
    let some = "@id(\"m.q\")\nrecord P { @id(\"m.q.x\") x: i64, y: i64 }";
    assert!(refused(&source(some, sorted)).0.starts_with("SPX-T"));
    let listed = canonical(&source("@id(\"m.q\")\nrecord P { x: i64 }", row));
    assert!(!listed.contains("@id(\"m.q.x\")"), "{listed}");
    // A function of that name is what the call means.
    let own = source("record P { x: i64 }\nfn P(x: i64) -> i64 { x }", "P(3);");
    assert!(parse(&own, Path::new("rows.spx")).map_or(true, |program| {
        format::canonical(&program).contains("P(3)")
    }));
}

#[test]
fn a_fallback_and_tuple_names_stay_exact() {
    let source = |body: &str| {
        format!("module m;\n@id(\"m.main\")\nfn main() -> i64\n{{\n    {body}\n    0\n}}\n")
    };
    for (body, code) in [
        // A call would run although there is a value.
        (
            "let n = string_to_i64(\"1\").unwrap_or(string_len(\"a\"));",
            "SPX-T203",
        ),
        ("let v = [1.5, 2];", "SPX-T262"),
        ("let v = [(1, 2)]; for (a, b, c) in v { }", "SPX-T284"),
        ("let v = [1, 2]; for (a, b) in v { }", "SPX-T284"),
        (
            "let m: Map<string, i64> = map_new(4); for (a, b, c) in m { }",
            "SPX-T284",
        ),
    ] {
        assert_eq!(refused(&source(body)).0, code, "{body}");
    }
}

const ARMS: &str = r##"module app.arms;

variant Light { Red, Green, Dim { level: i64 } }

record Shown { name: string, next: Light, ticks: i64 }

fn table(light: Light) -> (string, i64)
{
    match light { Red => ("red", 3), Green => { ("green", 2) }, Light::Dim { level: n } => ("dim", n), }
}

fn shown(n: i64) -> Shown
{
    match n * 2 {
        0 => Shown { name: "zero", next: Green, ticks: 1 },
        other => Shown { name: "n" + string_from_i64(other), next: Red, ticks: other },
    }
}

fn found(text: borrow str) -> (string, i64)
{
    if let Some(n) = string_to_i64(string_from_str(text)) { ("number", n) } else { ("text", 0) }
}

@id("app.arms.main")
fn main() -> i64
{
    for i in 0..3 {
        let light = if i == 0 { Red } else { if i == 1 { Green } else { Light::Dim { level: 7 } } };
        let (name, ticks) = table(light);
        let (short, n) = match i { 0 => ("a", 1), _ => ("b", 2), };
        println("{name} {ticks} {short} {n}");
    }
    let last = shown(0);
    println("{last.name} {}", match last.next { Light::Green => "go", _ => "stop", });
    let two = shown(2);
    let (kind, twelve) = found("12");
    let (other, none) = found("x");
    println("{two.name} {kind} {twelve} {other} {none}");
    0
}
"##;

/// Arms that build one record with a text become that record with a `match` for
/// each field; the matched value is computed once.
#[test]
fn arms_build_a_record_that_owns_a_text() {
    let text = canonical(ARMS);
    assert!(!text.contains("=> TupleStringI64"), "{text}");
    assert_eq!(text.matches("match n * 2").count(), 0, "{text}");
    assert_eq!(text.matches(" = n * 2;").count(), 1, "{text}");
    default_prints(
        ARMS,
        0,
        "red 3 a 1\ngreen 2 b 2\ndim 7 b 2\nzero go\nn4 number 12 text 0\n",
    );
    for arms in [
        "0 if n > 1 => (\"a\", 1), _ => (\"b\", 2)",
        "0 => { println(\"x\"); (\"a\", 1) }, _ => (\"b\", 2)",
    ] {
        let source = format!(
            "module m;\n@id(\"m.f\")\nfn f(n: i64) -> (string, i64)\n{{\n    match n {{ {arms}, }}\n}}\n\
             @id(\"m.main\")\nfn main() -> i64\n{{\n    f(1).1\n}}\n"
        );
        assert_eq!(refused(&source).0, "SPX-T258", "{arms}");
    }
}

const VARIANTS: &str = r##"module app.next;

variant Light { Red, Green, Dim { level: i64 } }

record State { light: Light, left: i64 }

fn next(light: Light) -> (Light, i64)
{
    match light {
        Red => (Green, 2),
        Green => (Light::Dim { level: 5 }, 1),
        Light::Dim { level: n } => (Red, n),
    }
}

fn name(light: Light) -> string
{
    match light { Red => "red", Green => "green", Light::Dim { level: n } => string_format("dim {n}"), }
}

@id("app.next.main")
fn main() -> i64
{
    let mut light = Red;
    let mut state = State { light: Red, left: 0 };
    for i in 0..4 {
        let (after, left) = next(light);
        light = after;
        state = State { light: after, left: left + i };
        println("{} {}", name(state.light), state.left);
    }
    let pair = (Light::Green, "last");
    println("{} {}", name(pair.0), pair.1);
    0
}
"##;

/// A variant is an element of a tuple and a field of a record that the steps
/// of a function build, read and replace. A loop that passes the variant of
/// an outer name by value is still refused: the admission of loop bodies
/// takes a place that is a scalar only ("while loop places must be Copy
/// scalars"), so the loop is `SPX-T252` at `next(light)`.
#[test]
fn a_tuple_holds_a_variant() {
    let text = canonical(VARIANTS);
    for form in [
        "record TupleOfLight_I64 {",
        "first: Light,",
        "record TupleOfLight_String {",
    ] {
        assert!(text.contains(form), "{form}\n{text}");
    }
    let (status, stdout, stderr) = super::run(VARIANTS, false);
    assert_eq!((status, stdout.as_str()), (Some(1), ""), "{stderr}");
    assert!(stderr.contains("error[SPX-T252]: a loop body cannot use a whole value"));
    assert!(stderr.contains("main.spx:27:29"), "{stderr}");
    // The same steps without the loop.
    let from = VARIANTS.find("    for i in 0..4 {").unwrap();
    let until = VARIANTS.find("    let pair = ").unwrap();
    let steps = "    let (after, left) = next(light);\n    light = after;\n    \
        state = State { light: after, left: left };\n    \
        println(\"{} {}\", name(state.light), state.left);\n    \
        let (then, more) = next(light);\n    \
        state = State { light: then, left: more + 1 };\n    \
        println(\"{} {}\", name(state.light), state.left);\n";
    let unrolled = format!("{}{steps}{}", &VARIANTS[..from], &VARIANTS[until..]);
    for native in super::engines() {
        let shown = "green 2\ndim 5 2\ngreen last\n".to_owned();
        assert_eq!(
            super::run(&unrolled, native),
            (Some(0), shown, String::new()),
            "native={native}"
        );
    }
}
