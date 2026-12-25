//! `f(n)?` that takes a scalar out of a `Result` or an `Option`, in a function
//! whose own result owns data (#3030). Each was refused with `SPX-H006`,
//! `SPX-T218` or `SPX-T252`. The parser writes the two paths, so a program with
//! `?` runs like the one with the arms written out.

use std::path::Path;

use super::owned_match_handoffs::web_repeats;
use super::owned_record_outcomes::agrees;
use semaprax::{format, graph, hir, parse, parse_with_comments, verify};

const SOURCE: &str = r#"module test.copy_try_owned;

@id("y.parse")
fn parse(n: i64) -> Result<i64, i64> { if n > 3 { Ok(n - 3) } else { Err(n) } }

@id("y.half")
fn half(n: i64) -> Option<i64> { if n % 2 == 0 { Some(n / 2) } else { None } }

@id("y.big")
fn big(n: i64) -> Result<bool, i64> { if n > 0 { Ok(n > 9) } else { Err(9) } }

@id("y.pass")
fn pass(text: string) -> string { text }

@id("y.whole")
fn whole(n: i64) -> Result<string, i64>
{
    let q = parse(n)?;
    Ok(string_from_i64(q))
}

@id("y.operand")
fn operand(n: i64) -> Result<string, i64>
{
    Ok(string_concat("n", string_from_i64(parse(parse(n)? + 1)? * 200)))
}

@id("y.beside")
fn beside(n: i64) -> Result<string, i64>
{
    let held = "held";
    let a = parse(n)?;
    let b = parse(a + 1)?;
    if b > 5 { return Ok(held); }
    Ok(held + string_from_i64(a * 10 + b))
}

@id("y.branch")
fn branch(n: i64) -> Result<string, i64>
{
    Ok(if n > 9 { let q = parse(n - 9)?; pass(string_from_i64(q)) } else { "bb" })
}

@id("y.condition")
fn condition(n: i64) -> Result<string, i64>
{
    if big(n)? { Ok("big") } else { Ok("small") }
}

@id("y.arm")
fn arm(n: i64) -> Result<string, i64>
{
    let v = match half(n) { Some(_h) => "even", None => { let q = parse(n)?; string_from_i64(q * 100) }, };
    Ok(v)
}

@id("y.nested")
fn nested(n: i64) -> Result<string, i64>
{
    Ok(pass({ let t = n + 1; { let q = parse(t)?; if q > 2 { "more" } else { string_from_i64(q) } } }))
}

@id("y.option")
fn option(n: i64) -> Option<string>
{
    let h = half(n)?;
    Some(string_from_i64(h * 1000))
}

@id("y.bytes")
fn bytes(n: i64) -> Result<Bytes, i64>
{
    let q = parse(n)?;
    Ok(if q > 1 { bytes_zeroed(3usize) } else { bytes_zeroed(2usize) })
}

@id("y.loops")
fn loops(n: i64) -> Result<string, i64>
{
    let mut text = "t";
    let mut total = 0;
    for i in 0..n {
        let v = parse(9 - i)?;
        total += parse(v + 3)?;
        if v > 5 {
            parse(v)?;
            text = text + "x";
        }
    }
    let last = parse(total)?;
    Ok(text + string_from_i64(last))
}

@id("y.written")
fn written(n: i64) -> Result<string, i64>
{
    let v = match parse(n) { Ok(v) => v, Err(e) => { return Err(e + 1); }, };
    let Ok(w) = parse(v + 2) else { return Err(50); };
    Ok(string_from_i64(v * 10 + w))
}

@id("y.size")
fn size(value: own Result<string, i64>) -> i64 { match value { Ok(text) => string_len(text), Err(e) => 0 - e, } }

@id("y.option-size")
fn option_size(value: own Option<string>) -> i64 { match value { Some(text) => string_len(text), None => 0 - 1, } }

@id("y.bytes-size")
fn bytes_size(value: own Result<Bytes, i64>) -> i64 { match value { Ok(_data) => 7, Err(e) => 0 - e, } }

@id("y.failure")
fn failure() -> i64
{
    let kept = size(beside(9));
    1 / (kept - 6)
}

@id("app.main")
fn main() -> i64
{
    let mut sum = 0;
    for n in 0..14 {
        sum = sum * 3 + size(whole(n)) + size(operand(n)) * 2 + size(beside(n)) * 3 + size(branch(n)) * 4;
        sum = sum % 1000003 + size(condition(n)) + size(arm(n)) * 5 + size(nested(n)) * 6 + option_size(option(n)) * 7;
        sum = sum * 2 + size(loops(n)) * 8 + size(written(n)) * 9;
    }
    sum + bytes_size(bytes(3)) + bytes_size(bytes(9)) * 100
}
"#;

#[test]
fn a_scalar_question_mark_beside_an_owned_result_runs_on_every_engine() {
    agrees(SOURCE, "y", 1_826_878);
    web_repeats(SOURCE, 1_826_878);
}

/// The canonical text shows the two paths and is the same program.
#[test]
fn the_canonical_text_is_the_same_program() {
    let path = Path::new("copy-try-owned.spx");
    let program = parse(SOURCE, path).unwrap();
    let text = format::canonical(&program);
    assert!(!text.contains(")?"), "{text}");
    let again = parse(&text, path).unwrap();
    assert_eq!(text, format::canonical(&again));
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&again).unwrap()
    );
    hir::validate(&hir::resolve(&program).unwrap()).unwrap();
}

fn function(body: &str) -> String {
    format!(
        r#"module test.copy_try_refused;
@id("r.parse") fn parse(n: i64) -> Result<i64, i64> {{ if n > 3 {{ Ok(n - 3) }} else {{ Err(n) }} }}
@id("r.text") fn text(n: i64) -> string {{ "t" + string_from_i64(n) }}
@id("r.f") fn f(n: i64) -> Result<string, i64> {{ {body} }}
@id("app.main") fn main() -> i64 {{ 0 }}
"#
    )
}

/// The errors of `check`: some are found while the program is resolved.
fn refusals(source: &str) -> Vec<&'static str> {
    let codes = |errors: Vec<semaprax::diagnostic::Diagnostic>| {
        errors.into_iter().map(|error| error.code).collect()
    };
    match semaprax::check(source, "refused.spx") {
        Ok(program) => hir::resolve(&program).map_or_else(codes, |_| Vec::new()),
        Err(errors) => codes(errors),
    }
}

/// A `?` that something else runs before, that may not run at all, or whose
/// branch goes on with other code keeps its refusal.
#[test]
fn other_question_marks_stay_refused() {
    for (body, code) in [
        ("Ok(string_from_i64(1 / (n - 5) + parse(n)?))", "SPX-H006"),
        ("Ok(string_concat(text(n), string_from_i64(parse(n)?)))", "SPX-H006"),
        ("if n > 4 && parse(n)? > 2 { Ok(\"a\") } else { Ok(\"b\") }", "SPX-H006"),
        ("let v = if n > 4 { parse(n)? } else { 3 }; Ok(string_from_i64(v))", "SPX-H006"),
        ("Ok(match n { 0 => \"a\", k if k > 4 => { let q = parse(k)?; string_from_i64(q) }, _ => \"b\", })", "SPX-H006"),
        ("let mut t = \"a\"; for i in 0..n { t = t + string_from_i64(parse(i)?); } Ok(t)", "SPX-T252"),
    ] {
        let errors = refusals(&function(body));
        assert!(errors.contains(&code), "{body}: {errors:?}");
    }
}

/// Each `?` nests the rest of its block, so a chain has a bound.
#[test]
fn a_long_chain_is_bounded() {
    let chain = |count: usize| {
        let lets: String = (0..count)
            .map(|at| format!("let v{at} = parse(n + {at})?;\n"))
            .collect();
        function(&format!("{lets} Ok(string_from_i64(v{}))", count - 1))
    };
    assert!(refusals(&chain(30)).is_empty());
    assert_eq!(refusals(&chain(200)), ["SPX-H006"]);
}

#[test]
fn comments_are_kept() {
    let source = function(
        "// one\n    let v = parse(n)?; // two\n    // three\n    Ok(string_from_i64(v)) // four\n",
    );
    let (program, comments) = parse_with_comments(&source, Path::new("comments.spx")).unwrap();
    assert!(verify::verify(&program)
        .iter()
        .all(|item| !item.severity.is_error()));
    let text = format::comments::canonical_with_comments(&program, &comments);
    for comment in ["// one", "// two", "// three", "// four"] {
        assert_eq!(text.matches(comment).count(), 1, "{text}");
    }
}

/// A `?` at a value in the braces of a template is the `?` behind it.
const TEMPLATES: &str = r##"module cli.probe;

permit { process.stdout.write }

fn half(n: i64) -> Option<i64> { if n % 2 == 0 { Some(n / 2) } else { None } }

fn big(n: i64) -> Option<string> { Some(f"big {half(n)?}") }

fn digit(text: borrow str) -> Result<i64, i64> {
    match string_to_i64(text) { Some(n) => Ok(n), None => Err(7), }
}

fn line(at: i64, text: borrow str) -> Result<string, i64> {
    let shown = f"{at}: {digit(text)?}!";
    Ok(shown)
}

fn told(n: i64) -> Option<i64> uses { process.stdout.write } {
    println("{half(n)? + 1} of {n}");
    Some(n)
}

fn main() -> i64 uses { process.stdout.write } {
    for n in [6, 7] {
        match big(n) { Some(text) => println(text), None => println("odd"), }
        match told(n) { Some(k) => println("{k}"), None => println("none"), }
    }
    for text in ["42", "x"] {
        match line(3, text) { Ok(shown) => println(shown), Err(code) => println("{code}"), }
    }
    0
}
"##;

#[test]
fn a_value_in_a_template_may_leave_the_function() {
    let expected = "big 3\n4 of 6\n6\nodd\nnone\n3: 42!\n7\n";
    super::web_command_input::Program::new(TEMPLATES).gives(&[], b"", (0, "", expected));
}
