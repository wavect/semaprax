//! An `Option` or a `Result` that holds a list or a map (#3068): the record
//! that stands for it, on the interpreter, native C11 and the default web
//! package, as written and as `fmt` prints it.

use super::{default_fails, default_prints};
use semaprax::{graph, parse};
use std::path::Path;

/// `source` prints `stdout`, and so does the text that `fmt` prints for it,
/// which `fmt` leaves as it is and which is the same program: `fmt` gives a
/// `main` without `@id` the identity of its module, so the graphs agree for
/// the source with that identity.
pub(super) fn runs(source: &str, stdout: &str) -> String {
    let printed = semaprax::formatted(source, "outcomes.spx")
        .unwrap_or_else(|error| panic!("{error:?}\n{source}"));
    assert_eq!(
        semaprax::formatted(&printed, "outcomes.spx").unwrap(),
        printed,
        "{source}"
    );
    let path = Path::new("outcomes.spx");
    let named = source.replace("fn main()", "@id(\"outcomes.main\")\nfn main()");
    assert_eq!(
        graph::to_json(&parse(&named, path).unwrap()).unwrap(),
        graph::to_json(&parse(&printed, path).unwrap()).unwrap(),
        "{printed}"
    );
    default_prints(source, 0, stdout);
    default_prints(&printed, 0, stdout);
    printed
}

/// The refusal of `source` with `code`, from the parser or from the verifier.
pub(super) fn refused(source: &str, code: &str) -> semaprax::diagnostic::Diagnostic {
    let Err(errors) = semaprax::check(source, "outcomes.spx") else {
        panic!("accepted: {source}");
    };
    let codes: Vec<&str> = errors.iter().map(|error| error.code).collect();
    (errors.iter().find(|error| error.code == code))
        .unwrap_or_else(|| panic!("{codes:?}\n{source}"))
        .clone()
}

const EVENS: &str = "fn evens(n: i64) -> Result<Vec<i64>, string> {\n    \
    if n < 0 { return Err(\"negative\"); }\n    \
    let mut out: Vec<i64> = [];\n    \
    for i in 0..n { if i % 2 == 0 { out.push(i); } }\n    \
    Ok(out)\n}\n";

/// `Result<Vec<i64>, string>` as a result: `match` reads the list or the
/// text, and the record that stands for it is an ordinary declaration of the
/// printed text.
#[test]
fn a_match_reads_the_list_or_the_text_of_a_result() {
    let printed = runs(
        &format!(
            "{EVENS}fn main() {{\n    \
             match evens(5) {{ Ok(v) => println(v.len()), Err(e) => println(e), }}\n    \
             match evens(-1) {{ Ok(v) => println(v.len()), Err(e) => println(e), }}\n}}\n"
        ),
        "3\nnegative\n",
    );
    for explicit in [
        "record ResultOfVecI64OrString",
        "value: Vec<i64>,",
        "error: string,",
        "-> ResultOfVecI64OrString",
    ] {
        assert!(printed.contains(explicit), "{explicit}\n{printed}");
    }
    assert!(!printed.contains("Result<Vec<i64>"), "{printed}");
}

/// `evens(n)?` leaves with the error, in a function that returns a number and
/// in one that returns a list again.
#[test]
fn a_question_mark_passes_the_text_on_and_keeps_the_list() {
    runs(
        &format!(
            "{EVENS}fn total(n: i64) -> Result<i64, string> {{\n    \
             let v = evens(n)?;\n    \
             Ok(v.sum())\n}}\n\
             fn doubled(n: i64) -> Result<Vec<i64>, string> {{\n    \
             let v = evens(n)?;\n    \
             let mut out: Vec<i64> = [];\n    \
             for x in v {{ out.push(x * 2); }}\n    \
             Ok(out)\n}}\n\
             fn main() {{\n    \
             match total(7) {{ Ok(n) => println(n), Err(e) => println(e), }}\n    \
             match total(-2) {{ Ok(n) => println(n), Err(e) => println(e), }}\n    \
             match doubled(5) {{ Ok(v) => println(v), Err(e) => println(e), }}\n    \
             match doubled(-5) {{ Ok(v) => println(v), Err(e) => println(e), }}\n}}\n"
        ),
        "12\nnegative\n[0, 4, 8]\nnegative\n",
    );
}

/// A local holds the result: `is_ok()` takes nothing out of it, and
/// `unwrap_or` gives the list or the one beside it.
#[test]
fn a_local_is_tested_and_unwrapped() {
    runs(
        &format!(
            "{EVENS}fn main() {{\n    \
             let r = evens(4);\n    \
             println(r.is_ok());\n    \
             let spare: Vec<i64> = [];\n    \
             let d: Vec<i64> = r.unwrap_or(spare);\n    \
             println(d);\n    \
             let s = evens(-4);\n    \
             println(s.is_err());\n    \
             let other: Vec<i64> = [7];\n    \
             let e: Vec<i64> = s.unwrap_or(other);\n    \
             println(e);\n}}\n"
        ),
        "true\n[0, 2]\ntrue\n[7]\n",
    );
}

/// An arm that leaves is an `if` before its statement, also in a loop: the
/// `Option` of `string_to_i64`. `?` passes the text of a list result on. On a
/// `Result<i64, string>` in such a function `?` stays refused, as it is in
/// any function.
#[test]
fn an_arm_and_a_question_mark_leave_a_loop_with_the_error() {
    runs(
        "fn numbers(line: string) -> Result<Vec<i64>, string> {\n    \
         let mut out: Vec<i64> = [];\n    \
         for part in line.split(\",\") {\n        \
         let n = match string_to_i64(part) { Some(n) => n, None => { return Err(\"no number\"); } };\n        \
         out.push(n);\n    }\n    \
         Ok(out)\n}\n\
         fn ports(line: string) -> Result<Vec<i64>, string> {\n    \
         let read = numbers(line)?;\n    \
         let mut out: Vec<i64> = [];\n    \
         for n in read { out.push(n + 8000); }\n    \
         Ok(out)\n}\n\
         fn main() {\n    \
         match numbers(\"1,2,3\") { Ok(v) => println(v), Err(e) => println(e), }\n    \
         match numbers(\"1,x\") { Ok(v) => println(v), Err(e) => println(e), }\n    \
         match ports(\"5,6\") { Ok(v) => println(v), Err(e) => println(e), }\n    \
         match ports(\"5,q\") { Ok(v) => println(v), Err(e) => println(e), }\n}\n",
        "[1, 2, 3]\nno number\n[8005, 8006]\nno number\n",
    );
}

/// `Option<Vec<string>>` and `Result<Vec<Point>, string>`: `if let` and a
/// `match` whose arm leaves the function.
#[test]
fn an_option_of_texts_and_a_result_of_rows() {
    runs(
        "record Point { x: i64, y: i64 }\n\
         fn words(n: i64) -> Option<Vec<string>> {\n    \
         if n == 0 { return None; }\n    \
         let mut out: Vec<string> = [];\n    \
         out.push(\"a\");\n    \
         if n > 1 { out.push(\"b\"); }\n    \
         Some(out)\n}\n\
         fn points(n: i64) -> Result<Vec<Point>, string> {\n    \
         if n > 2 { return Err(\"too many\"); }\n    \
         let mut out: Vec<Point> = [];\n    \
         for i in 0..n { out.push(Point { x: i, y: i * 2 }); }\n    \
         Ok(out)\n}\n\
         fn last(n: i64) -> Result<i64, string> {\n    \
         let v: Vec<Point> = match points(n) { Ok(v) => v, Err(e) => { return Err(e); } };\n    \
         Ok(v[1].y)\n}\n\
         fn main() {\n    \
         if let Some(v) = words(2) { println(v.len()); } else { println(\"none\"); }\n    \
         if let Some(v) = words(0) { println(v.len()); } else { println(\"none\"); }\n    \
         match last(2) { Ok(n) => println(n), Err(e) => println(e), }\n    \
         match last(3) { Ok(n) => println(n), Err(e) => println(e), }\n}\n",
        "2\nnone\n2\ntoo many\n",
    );
}

/// `Option<Map<string, i64>>`, on native C11 and the web package too.
#[test]
fn an_option_holds_a_map() {
    let printed = runs(
        "fn counts(n: i64) -> Option<Map<string, i64>> {\n    \
         if n < 0 { return None; }\n    \
         let mut m: Map<string, i64> = Map::new();\n    \
         m[\"n\"] = n;\n    \
         Some(m)\n}\n\
         fn main() {\n    \
         match counts(4) { Some(m) => println(m[\"n\"]), None => println(\"none\"), }\n    \
         match counts(-4) { Some(m) => println(m[\"n\"]), None => println(\"none\"), }\n}\n",
        "4\nnone\n",
    );
    assert!(printed.contains("record OptionOfMapStringI64"), "{printed}");
    assert!(printed.contains("value: Map<string, i64>,"), "{printed}");
}

/// A parameter of such a type, matched by the function that takes it.
#[test]
fn a_parameter_is_an_option_of_a_list() {
    runs(
        "fn pick(n: i64) -> Option<Vec<i64>> {\n    \
         if n == 0 { return None; }\n    \
         Some([n, n + 1])\n}\n\
         fn show(found: Option<Vec<i64>>) {\n    \
         match found { Some(v) => println(v), None => println(\"none\"), }\n}\n\
         fn main() {\n    \
         show(pick(3));\n    \
         show(pick(0));\n}\n",
        "[3, 4]\nnone\n",
    );
}

/// A run that fails while such records are alive, one of them taken apart,
/// fails the same way on every engine and keeps its output: native C11
/// releases each list and text once.
#[test]
fn a_failed_run_releases_the_lists_and_texts() {
    let source = format!(
        "{EVENS}fn main() {{\n    \
         let a = evens(5);\n    \
         let b = evens(-1);\n    \
         println(\"start\");\n    \
         match a {{ Ok(v) => println(v[7]), Err(e) => println(e), }}\n    \
         println(b.is_ok());\n}}\n"
    );
    default_fails(
        &source,
        ["vector index out of bounds"; 2],
        "semaprax.vec.v1 2",
    );
}

/// The side that is absent holds an empty value that no program reads: a
/// field of such a value is refused, and so is the name of its record.
#[test]
fn no_program_reads_the_side_that_is_absent() {
    for statements in [
        "let r = evens(2); let v = r.value; println(v.len());",
        "let r = evens(2); println(r.error);",
        "let r = evens(2); println(r.ok);",
        "let r = evens(2); let s = r with { ok: true }; println(s.is_ok());",
    ] {
        let source = format!("{EVENS}fn main() {{\n    {statements}\n}}\n");
        let error = refused(&source, "SPX-P106");
        let help = error.help.unwrap_or_default();
        assert!(help.contains("match r { Ok(v) =>"), "{statements}: {help}");
    }
    let named = refused(
        &format!(
            "{EVENS}fn main() {{\n    let r: ResultOfVecI64OrString = evens(2);\n    println(r.ok);\n}}\n"
        ),
        "SPX-P106",
    );
    let help = named.help.unwrap_or_default();
    assert!(help.contains("Result<Vec<i64>, string>"), "{help}");
}

/// The help of `one with { … }` names the record as the source does, where a
/// changed field keeps it under another name.
#[test]
fn the_help_of_a_record_update_shows_the_name_of_the_source() {
    let error = refused(
        "record Student { name: string, scores: Vec<i64> }\n\
         fn main() {\n    \
         let mut one = Student { name: \"z\", scores: [3, 1, 2] };\n    \
         one.scores.push(4);\n    \
         let two = one with { scores: [7] };\n    \
         println(two.scores);\n}\n",
        "SPX-T268",
    );
    let help = error.help.unwrap_or_default();
    assert!(help.contains("name: one.name"), "{help}");
    assert!(!help.contains("one_2"), "{help}");
}

const CONFIG: &str = "record Config { name: string, port: i64 }\n\
    variant ParseError { Bad { text: string }, Missing, At { line: i64, what: string } }\n\
    fn fail(n: i64) -> ParseError {\n    \
    if n == 0 { ParseError::Missing } else if n == 1 { ParseError::Bad { text: \"x\" } } else { ParseError::At { line: n, what: \"w\" } }\n}\n\
    fn config(n: i64) -> Result<Config, ParseError> {\n    \
    if n > 2 { return Ok(Config { name: \"c\", port: n }); }\n    \
    Err(fail(n))\n}\n";

/// `Result<Config, ParseError>` where the error is a variant with texts: the
/// record holds the fields of `Config`, the number of the case, the scalars
/// of every case and one text. An arm that leaves reads the error as the
/// variant again.
#[test]
fn a_match_reads_a_record_or_a_variant_with_a_text() {
    let printed = runs(
        &format!(
            "{CONFIG}fn name(n: i64) -> Result<string, string> {{\n    \
             let c: Config = match config(n) {{\n        \
             Ok(c) => c,\n        \
             Err(e) => {{\n            \
             let m = match e {{ ParseError::Bad {{ text }} => \"bad \" + text, ParseError::Missing => \"missing\", ParseError::At {{ line, what }} => what + line.to_string(), }};\n            \
             return Err(m);\n        }}\n    }};\n    \
             Ok(c.name + c.port.to_string())\n}}\n\
             fn show(n: i64) {{\n    \
             match name(n) {{ Ok(t) => println(t), Err(m) => println(m), }}\n}}\n\
             fn main() {{\n    show(0);\n    show(1);\n    show(2);\n    show(7);\n}}\n"
        ),
        "missing\nbad x\nw2\nc7\n",
    );
    for explicit in [
        "record ResultOfConfigOrParseError",
        "value_name: string,",
        "value_port: i64,",
        "error_case: i64,",
        "error_at_line: i64,",
        "error_text: string,",
    ] {
        assert!(printed.contains(explicit), "{explicit}\n{printed}");
    }
}

/// `config(n)?` passes the variant on, and the record is built again from
/// the value that it gave.
#[test]
fn a_question_mark_passes_a_variant_with_a_text_on() {
    runs(
        &format!(
            "{CONFIG}fn again(n: i64) -> Result<Config, ParseError> {{\n    \
             let c: Config = config(n)?;\n    \
             Ok(Config {{ name: c.name + \"!\", port: c.port + 1 }})\n}}\n\
             fn bump(n: i64) {{\n    \
             match again(n) {{\n        \
             Ok(c) => println(\"{{c.name}} {{c.port}}\"),\n        \
             Err(e) => match e {{ ParseError::Bad {{ text }} => println(\"bad \" + text), ParseError::Missing => println(\"missing\"), ParseError::At {{ line, what }} => println(what + line.to_string()), }},\n    }}\n}}\n\
             fn main() {{\n    bump(7);\n    bump(1);\n    bump(0);\n    bump(2);\n}}\n"
        ),
        "c! 8\nbad x\nmissing\nw2\n",
    );
}

const NUMBER: &str = "fn number(text: string) -> Result<i64, string> {\n    \
     match string_to_i64(text) { Some(n) => Ok(n), None => Err(\"bad \" + text), }\n}\n";

/// #3082: `number(part)?` inside a call in a loop, as the value of a `let`
/// and twice in one operator, in a function that returns a list or a text.
#[test]
fn a_question_mark_on_a_number_passes_its_text_on_into_a_list() {
    runs(
        &format!(
            "{NUMBER}fn numbers(line: string) -> Result<Vec<i64>, string> {{\n    \
             let mut out: Vec<i64> = [];\n    \
             for part in line.split(\" \") {{ out.push(number(part)?); }}\n    \
             Ok(out)\n}}\n\
             fn pair(a: string, b: string) -> Result<Vec<i64>, string> {{\n    \
             let first = number(a)?;\n    \
             let sum = number(a)? + number(b)?;\n    \
             let mut out: Vec<i64> = [];\n    \
             out.push(first);\n    \
             out.push(sum);\n    \
             Ok(out)\n}}\n\
             fn show(r: Result<Vec<i64>, string>) {{\n    \
             match r {{ Ok(v) => println(v), Err(e) => println(e), }}\n}}\n\
             fn main() {{\n    \
             show(numbers(\"1 2 3\"));\n    \
             show(numbers(\"1 x 3\"));\n    \
             show(pair(\"4\", \"5\"));\n    \
             show(pair(\"p\", \"5\"));\n    \
             show(pair(\"4\", \"q\"));\n}}\n"
        ),
        "[1, 2, 3]\nbad x\n[4, 9]\nbad p\nbad q\n",
    );
}

/// #3082: an arm that leaves and an arm that builds, on such a result at the
/// end of a function, and `Ok([])`.
#[test]
fn an_arm_on_a_number_leaves_or_builds_the_list() {
    runs(
        &format!(
            "{NUMBER}fn one(text: string) -> Result<Vec<i64>, string> {{\n    \
             let n = match number(text) {{ Ok(n) => n, Err(e) => {{ return Err(\"one: \" + e); }} }};\n    \
             let mut out: Vec<i64> = [];\n    \
             out.push(n);\n    \
             Ok(out)\n}}\n\
             fn twice(text: string) -> Result<Vec<i64>, string> {{\n    \
             match number(text) {{ Ok(n) => Ok([n, n]), Err(e) => Err(\"twice: \" + e), }}\n}}\n\
             fn none(n: i64) -> Result<Vec<i64>, string> {{\n    \
             if n < 0 {{ return Err(\"negative\"); }}\n    \
             Ok([])\n}}\n\
             fn show(r: Result<Vec<i64>, string>) {{\n    \
             match r {{ Ok(v) => println(v), Err(e) => println(e), }}\n}}\n\
             fn main() {{\n    \
             show(one(\"7\"));\n    \
             show(one(\"s\"));\n    \
             show(twice(\"3\"));\n    \
             show(twice(\"t\"));\n    \
             show(none(1));\n    \
             show(none(-1));\n}}\n"
        ),
        "[7]\none: bad s\n[3, 3]\ntwice: bad t\n[]\nnegative\n",
    );
}

/// #3082: a `?` behind a call of its statement would run before that call,
/// so it is refused with the `let` to write.
#[test]
fn a_question_mark_behind_a_call_is_refused() {
    let source = format!(
        "{NUMBER}fn noisy(n: i64) -> i64 {{ println(n); n }}\n\
         fn sum(text: string) -> Result<Vec<i64>, string> {{\n    \
         let total = noisy(1) + number(text)?;\n    \
         Ok([total])\n}}\n\
         fn main() {{\n    \
         match sum(\"2\") {{ Ok(v) => println(v), Err(e) => println(e), }}\n}}\n"
    );
    let refusal = refused(&source, "SPX-P106");
    assert!(
        refusal.message.contains("this `?` comes after a call"),
        "{refusal:?}"
    );
    let help = refusal.help.clone().unwrap_or_default();
    assert!(help.contains("let n = number(text)?;"), "{help}");
}

/// The error leaves a partly populated list and an active split traversal.
/// Check the native allocation ledger after both outcomes, including repeats.
#[test]
fn forwarding_a_number_error_balances_native_owners() {
    let source = format!(
        r#"module app.forward;
{NUMBER}
fn numbers(line: string) -> Result<Vec<i64>, string> {{
    let mut out: Vec<i64> = [];
    for part in line.split(" ") {{ out.push(number(part)?); }}
    Ok(out)
}}

fn count(line: string) -> i64 {{
    match numbers(line) {{
        Ok(values) => values.len() as i64,
        Err(message) => if message == "bad x" {{ -1 }} else {{ -2 }},
    }}
}}

@id("app.forward.error")
fn on_error() -> i64 {{ count("1 x 3") }}

@id("app.forward.main")
fn main() -> i64 {{ count("1 2 3") }}
"#
    );
    super::super::map_collections_v2::native_balances_owners(
        &source,
        &[("app.forward.main", "ok|3"), ("app.forward.error", "ok|-1")],
    );
}
