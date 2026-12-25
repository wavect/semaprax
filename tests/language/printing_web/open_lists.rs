//! Empty lists and maps that take their type from a later use, cases by their
//! bare names, and lines whose braces name a value (#3036).

use super::default_prints;
use semaprax::{format, parse, verify};
use std::path::Path;

const SOURCE: &str = r##"module app.open;

record Item { name: string, count: i64 }

variant Light { Red, Green, Yellow }

fn total(items: borrow Vec<i64>) -> i64
{
    let mut sum = 0;
    for item in items { sum += item; }
    sum
}

fn squares(count: i64) -> Vec<i64>
{
    let mut out = [];
    for i in 0..count { out.push(i * i); }
    out
}

fn none() -> Vec<string>
{
    let out = [];
    out
}

fn ticks(light: Light) -> i64
{
    match light { Red => 3, Green => 2, Yellow => 1, }
}

fn next(light: Light) -> Light
{
    match light { Red => Green, Green => Yellow, Yellow => Red, }
}

@id("app.open.main")
fn main() -> i64
{
    let mut items = [];
    for word in "pen,book".split(",") { items.push(Item(word, 2)); }
    let mut marks = [];
    let mut flags = [];
    for ch in "a#b" {
        marks.push(ch);
        flags.push(if ch == '#' { 1 } else { 0 });
    }
    let empty = [];
    let mut names = map_new(4);
    names.insert(7, "seven");
    let mut seen = map_new(4);
    seen["a"] = true;
    let mut counts = map_new(4);
    counts.insert("a", items.len());
    let bytes = [];
    println("{} {} {} {}", items[1].name, marks[1], flags[1], total(empty));
    println("{} {} {}", names.get_or(7, ""), seen.get_or("a", false), counts["a"]);
    println("{} {} {}", total(squares(4)), none().len(), byte_len(array_as_slice(bytes)));
    let light = next(Red);
    println("{} {}", ticks(light), ticks(next(light)));
    0
}
"##;

fn canonical(source: &str) -> String {
    let path = Path::new("open.spx");
    let program = parse(source, path).unwrap_or_else(|error| panic!("{error}\n{source}"));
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
    let path = Path::new("open.spx");
    let found = match parse(source, path) {
        Err(error) => error,
        Ok(program) => verify::verify(&program)
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| panic!("{source}")),
    };
    (
        found.code,
        format!("{found}\n{}", found.help.as_deref().unwrap_or_default()),
    )
}

fn body(types: &str, body: &str) -> String {
    format!("module m;\n{types}\n@id(\"m.main\")\nfn main() -> i64\n{{\n    {body}\n    0\n}}\n")
}

#[test]
fn a_later_use_gives_an_empty_list_its_type() {
    let text = canonical(SOURCE);
    for form in [
        "let mut out: Vec<i64> = ",
        "let out: Vec<string> = ",
        "let mut items: Vec<Item> = ",
        "let mut marks: Vec<char> = ",
        "let mut flags: Vec<i64> = ",
        "let empty: Vec<i64> = ",
        "let mut names: Map<i64, string> = ",
        "let mut seen: Map<string, bool> = ",
        "let mut counts = map_new(",
        "let bytes = [];",
        "Light::Red {} => Light::Green {}",
        "next(Light::Red {})",
    ] {
        assert!(text.contains(form), "{form}\n{text}");
    }
    default_prints(SOURCE, 0, "book # 1 0\nseven true 2\n14 0 0\n2 1\n");
}

#[test]
fn a_list_that_nothing_fills_is_refused_or_stays_a_byte_array() {
    let (code, text) = refused(&body("", "let mut v = []; v.len();"));
    assert_eq!(code, "SPX-T262");
    assert!(text.contains("`let mut v: Vec<i64> = [];`"), "{text}");
    // The inner name is another one, so the outer list stays what it was.
    let source = body(
        "",
        "let v = []; if 1 == 1 { let v = unknown(); v.push(1); } byte_len(array_as_slice(v));",
    );
    assert!(parse(&source, Path::new("open.spx"))
        .map_or(true, |program| format::canonical(&program)
            .contains("let v = [];")));
    // A later push of another type is refused as for a declared vector.
    let source = body("", "let mut v = []; v.push(1); v.push(\"a\");");
    assert_eq!(refused(&source).0, "SPX-T205");
}

#[test]
fn a_bare_case_is_not_read_where_the_name_has_a_meaning() {
    let light = "variant Light { Red, Green }";
    let two = "variant Light { Red, Green }\nvariant Wine { Red, White }";
    assert_eq!(refused(&body(two, "let l = Red;")).0, "SPX-T202");
    for own in [
        "let Red = 4; Red + 1;",
        "let n = match 3 { Red => Red, }; n + 1;",
        "let n = match 3 { Red => 1, Green => 2, }; n + 1;",
    ] {
        let text = canonical(&body(light, own));
        assert!(!text.contains("Light::Red"), "{text}");
    }
    let text = canonical(&body(
        two,
        "let l = Light::Red; match l { Red => 1, Green => 2, };",
    ));
    assert!(text.contains("Light::Red {} => 1"), "{text}");
}

#[test]
fn a_table_of_tuples_is_read_by_index() {
    let source = body(
        "",
        "let lights = [(\"red\", 3), (\"green\", 2)]; let mut at = 0; at += 1; \
         println(\"{} {}\", lights[at].0, lights[at].1 + lights[0].1);",
    );
    let text = canonical(&source);
    assert!(
        text.contains("vec_field<TupleStringI64>(lights, usize_from_i64(at), \"first\")"),
        "{text}"
    );
    default_prints(&source, 0, "green 5\n");
}

/// The statements before each line with a value in braces.
const VALUES: &str = "let n = 2; let x = 1.5; let name = \"Ada\"; let v = [4, 5]; \
    let row = Row(\"tea\", 3); let pair = (\"a\", 7); let c = 'z'; let mut at = 0; at += 1;";
const ROW: &str = "record Row { item: string, count: i64 }";

/// A value in braces, the value behind the template, and what both print.
const FIELDS: [(&str, &str, &str); 12] = [
    ("println(\"{n}\");", "println(\"{}\", n);", "2\n"),
    (
        "print(\"{x:.2}|{n:>3}|{x} \");",
        "print(\"{:.2}|{:>3}|{} \", x, n, x);",
        "1.50|  2|1.500000 ",
    ),
    (
        "println(\"{name} {row.item} {row.count}\");",
        "println(\"{} {} {}\", name, row.item, row.count);",
        "Ada tea 3\n",
    ),
    (
        "println(\"{v[1]} {v[at]} {v[at - 1]} {v.len()}\");",
        "println(\"{} {} {} {}\", v[1], v[at], v[at - 1], v.len());",
        "5 5 4 2\n",
    ),
    (
        "println(\"{pair.0}{pair.1:03}{c}\");",
        "println(\"{}{:03}{}\", pair.0, pair.1, c);",
        "a007z\n",
    ),
    (
        "println(\"{} {n} {:.1}\", name, x);",
        "println(\"{} {} {:.1}\", name, n, x);",
        "Ada 2 1.5\n",
    ),
    (
        "println(\"{n * 2 + at} \\\"é\\u{e9}\\\" {string_len(name)}\");",
        "println(\"{} \\\"éé\\\" {}\", n * 2 + at, string_len(name));",
        "5 \"éé\" 3\n",
    ),
    (
        "println(string_format(\"<{name}>\") + string_format(\"{n}\"));",
        "println(string_format(\"<{}>\", name) + string_format(\"{}\", n));",
        "<Ada>2\n",
    ),
    (
        "println(\"{{n}} {n}\");",
        "println(\"{{n}} {}\", n);",
        "{n} 2\n",
    ),
    ("println(\"{{n}}\");", "println(\"{}\", \"{n}\");", "{n}\n"),
    (
        "println(\"{}\", \"{n}\");",
        "println(\"{}\", \"{n}\");",
        "{n}\n",
    ),
    (
        "println(\"{n: 1} {} {{}} a{color:red}\");",
        "println(\"{n: 1} {} {{}} a{color:red}\");",
        "{n: 1} {} {{}} a{color:red}\n",
    ),
];

#[test]
fn a_field_holds_its_value() {
    let mut lines = VALUES.to_owned();
    let mut printed = String::new();
    for (short, long, output) in FIELDS {
        let source = |line: &str| body(ROW, &format!("{VALUES} {line}"));
        assert_eq!(
            canonical(&source(short)),
            canonical(&source(long)),
            "{short}"
        );
        // The last line of `FIELDS` moves no name, and each runs on its own.
        lines.push_str(&format!(" {short}"));
        printed.push_str(output);
    }
    // `string_format` takes the text, so its line ends the names it reads.
    let own = lines.replace("string_format(\"<{name}>\")", "string_format(\"<{n}>\")");
    default_prints(&body(ROW, &own), 0, &printed.replace("<Ada>", "<2>"));
    let errors = "let n = 2; eprint(\"{n} \"); eprintln(\"{n:>2}\"); println(\"{n}\");";
    let long = "let n = 2; eprint(\"{} \", n); eprintln(\"{:>2}\", n); println(\"{}\", n);";
    assert_eq!(canonical(&body("", errors)), canonical(&body("", long)));
}

/// `fmt` writes a name or a field of one into the braces and any other value
/// behind the template; one text for both spellings.
#[test]
fn fmt_keeps_a_value_in_its_field() {
    let path = std::path::Path::new("fields.spx");
    let source = body(
        ROW,
        &format!(
            "{VALUES} println(\"{{}} {{}} {{:.2}}\", name, v[1], x); \
             println(\"{{row.item}}\"); println(\"{{}}\", \"{{n}}\"); println(\"{{x: 1}}\");"
        ),
    );
    let short = semaprax::formatted(&source, path).unwrap();
    for line in [
        "println(\"{name} {} {x:.2}\", v[1usize]);",
        "println(\"{row.item}\");",
        "println(\"{}\", \"{n}\");",
        "println(\"{x: 1}\");",
    ] {
        assert!(short.contains(line), "{line}\n{short}");
    }
    let full = canonical(&source);
    assert_eq!(canonical(&short), full);
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&full, path).unwrap(), short);
}

#[test]
fn a_name_in_braces_that_the_file_has_not_is_refused() {
    for line in [
        "println(\"{nmae}\");",
        "print(\"{n} {nmae.item}\");",
        "eprintln(\"{nmae:.2}\");",
        "eprint(\"{n + nmae}\");",
    ] {
        let (code, text) = refused(&body("", &format!("let n = 2; {line} n + 1;")));
        assert_eq!(code, "SPX-T204", "{line}");
        assert!(text.contains("names `nmae`"), "{line}\n{text}");
        assert!(text.contains("to print the braces"), "{line}\n{text}");
    }
}
