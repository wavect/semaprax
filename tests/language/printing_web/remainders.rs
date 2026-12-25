//! Forms that the first-hour probes left open (#3018, #3019, #3029, #3032):
//! the text of a borrowed record, the text a pattern binds, `Some(x)` as an
//! argument and `v[m[key]]`, on the interpreter, native C11 and the default
//! web package.

use super::default_prints;
use semaprax::{format, parse, verify};
use std::path::Path;

/// The explicit text of `source`, which reads as itself and prints the same.
fn prints(source: &str, stdout: &str) -> String {
    let path = Path::new("remainders.spx");
    let program = parse(source, path).unwrap_or_else(|error| panic!("{error}\n{source}"));
    let errors: Vec<_> = verify::verify(&program)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}\n{source}");
    let text = format::canonical(&program);
    assert_eq!(format::canonical(&parse(&text, path).unwrap()), text);
    default_prints(source, 0, stdout);
    default_prints(&text, 0, stdout);
    text
}

const USER: &str = r#"module m;

@id("m.user")
record User {
    @id("m.user.name")
    name: string,
    @id("m.user.age")
    age: i64,
}
"#;

/// Nothing moves out of a record that a function borrows, so a use of its text
/// that takes a `string` copies it: a format value, `+`, a `let`, a `push`, a
/// constructor, an argument and the result.
#[test]
fn the_text_of_a_borrowed_record_is_copied() {
    let source = format!(
        r#"{USER}
@id("m.keep")
fn keep(text: string) -> string {{ text }}

@id("m.size")
fn size(text: borrow str) -> i64 {{ string_len(string_from_str(text)) }}

@id("m.name")
fn name_of(user: borrow User) -> string {{ user.name }}

@id("m.show")
fn show(user: borrow User) -> string
{{
    let line = string_format("{{}} is {{}}", user.name, user.age);
    let name: string = user.name;
    let older = User {{ name: user.name, age: user.age + 1 }};
    let mut all: Vec<string> = [];
    for i in 0..2 {{
        all.push(user.name);
        if user.name.starts_with("A") {{ all.push("+" + user.name); }}
    }}
    line + "|" + name + "|" + older.name + keep(user.name) + all.join(",")
}}

@id("m.main")
fn main() -> i64
{{
    let user = User {{ name: "Ada", age: 36 }};
    println(show(user));
    println(name_of(user));
    println("{{}} {{}}", size(user.name), user.name.contains("d"));
    println("{{}}", user.name.replace("A", "I").split("d").len());
    0
}}
"#
    );
    let text = prints(
        &source,
        "Ada is 36|Ada|AdaAdaAda,+Ada,Ada,+Ada\nAda\n3 true\n2\n",
    );
    assert!(text.contains("string_as_str(user.name)"), "{text}");
}

/// `println(e)` prints the text that `Err(e)` binds, as `println("{e}")` does.
#[test]
fn a_line_prints_the_text_that_a_pattern_binds() {
    let source = r#"module m;

@id("m.half")
fn half(n: i64) -> Result<i64, string>
{
    if n % 2 == 0 { Ok(n / 2) } else { Err("odd") }
}

@id("m.word")
fn word(n: i64) -> Option<string>
{
    if n > 0 { Some("yes") } else { None }
}

@id("m.main")
fn main() -> i64
{
    match half(3) { Ok(v) => println("{v}"), Err(e) => println(e), }
    let r = half(4);
    match r { Ok(v) => println("{v}"), Err(e) => { println(e); } }
    if let Err(e) = half(5) { println(e); }
    if let Some(w) = word(1) { print(w); }
    match word(1) { Some(w) => println(w), None => println("no"), }
    0
}
"#;
    prints(source, "odd\n2\nodd\nyesyes\n");
}

/// The declared type of a parameter gives `Some`, `None`, `Ok` and `Err`
/// theirs, as a `let` and a result do.
#[test]
fn an_argument_is_an_outcome() {
    let source = r#"module m;

@id("m.or")
fn or_nine(value: Option<i64>) -> i64 { value.unwrap_or(9) }

@id("m.tell")
fn tell(outcome: own Result<i64, string>) -> string
{
    match own outcome { Ok(n) => string_format("ok {}", n), Err(e) => "no " + e, }
}

@id("m.main")
fn main() -> i64
{
    let mut total = or_nine(Some(2)) + or_nine(None);
    for i in 0..3 { total += or_nine(if i > 0 { Some(i) } else { None }); }
    println("{}", total);
    println(tell(Err("way")) + " " + tell(Ok(total)));
    0
}
"#;
    let text = prints(source, "23\nno way ok 23\n");
    assert!(
        text.contains("or_nine(Option<i64>::Some { value: 2 })"),
        "{text}"
    );
}

/// `m[key]` has the type of the values of `m` where an index, a comparison or
/// a `borrow str` parameter asks for it.
#[test]
fn a_map_read_is_an_index_a_count_and_a_text() {
    let source = format!(
        r#"{USER}
@id("m.size")
fn size(text: borrow str) -> i64 {{ string_len(string_from_str(text)) }}

@id("m.main")
fn main() -> i64
{{
    let mut users: Vec<User> = [];
    let mut place: Map<string, i64> = map_new();
    place["ada"] = users.len() as i64;
    users.push(User {{ name: "Ada", age: 36 }});
    place["bob"] = users.len() as i64;
    users.push(User {{ name: "Bob", age: 7 }});
    println("{{}} {{}}", users[place["bob"]].age, users[place["ada"]].name);
    let mut sizes: Map<string, usize> = map_new();
    sizes["k"] = users.len();
    let mut names: Map<string, string> = map_new();
    names["k"] = "four";
    println("{{}} {{}}", sizes["k"] < 5, size(names["k"]));
    0
}}
"#
    );
    prints(&source, "7 Ada\ntrue 4\n");
}

/// A map holds scalars and texts; the help names the place of a record.
#[test]
fn a_map_of_records_names_the_list_beside_it() {
    let source = "module m;\n@id(\"m.r\")\nrecord R { @id(\"m.r.a\") a: i64, }\n@id(\"m.main\")\nfn main() -> i64\n{\n    let m: Map<string, R> = map_new(4);\n    0\n}\n";
    let error = parse(source, Path::new("remainders.spx")).unwrap_err();
    assert_eq!(error.code, "SPX-T274", "{error}");
    let help = error.help.unwrap();
    assert!(help.contains("Map<string, i64>"), "{help}");
    assert!(help.contains("v[m[key]]"), "{help}");
}
