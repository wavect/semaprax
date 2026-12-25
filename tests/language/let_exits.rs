//! `let v = match c { 0 => { return 5; }, n => n, };` and the same with `if`:
//! the rest of the block runs in the one arm that goes on.

use std::path::Path;

use semaprax::{format, parse, parse_with_comments, verify};

const SOURCE: &str = r#"module test.letexit;

@id("pair")
record Pair {
    @id("pair.left")
    left: i64,
    @id("pair.right")
    right: i64,
}

@id("find")
fn find(c: i64) -> Option<i64> {
    if c > 3 { Option<i64>::Some { value: c } } else { Option<i64>::None {} }
}

@id("half")
fn half(c: i64) -> Result<i64, i64> {
    if c % 2 == 0 { Result<i64, i64>::Ok { value: c / 2 } } else { Result<i64, i64>::Err { error: c } }
}

@id("twice")
fn twice(c: i64) -> i64 {
    let value = match find(c) { Option::Some { value } => value, Option::None {} => { return 5; }, };
    let other = match half(value) {
        Result::Err { error } => { return error * 10; },
        Result::Ok { value } => value + 1,
    };
    value * 100 + other
}

@id("short")
fn short(c: i64) -> i64 {
    let v: i64 = match c { 0 => { return 50; }, 1 => { let a = c; return a; }, n => { let a = n * 2; a + 1 }, };
    let mut w = if v > 20 { return 7; } else if v == 5 { return 8; } else { v };
    w = w + 1;
    w
}

@id("held")
fn held(c: i64) -> i64 {
    let name = string_concat("ab", "c");
    let n = if let Option::Some { value } = find(c) { value * value } else { return string_len(name); };
    let pair = Pair { left: n, right: string_len(name) };
    pair.left + pair.right
}

@id("loops")
fn loops(c: i64) -> i64 {
    let mut i = 0;
    let mut total = 0;
    while i < 10 {
        i = i + 1;
        let v = match find(i) { Option::Some { value } => value, Option::None {} => { continue; }, };
        let w = if v == c { break; } else { v };
        total = total + w;
    }
    total
}

@id("text")
fn text(c: i64) -> string {
    let v = match find(c) { Option::None {} => { return "none!"; }, Option::Some { value } => value, };
    if v > 5 { "big" } else { "ok" }
}

@id("let.failure")
fn failure() -> i64 {
    let name = string_concat("ab", "c");
    let v = match find(9) { Option::Some { value } => 1 / (value - 9), Option::None {} => { return 1; }, };
    v + string_len(name)
}

@id("app.main")
fn main() -> i64 {
    let words = text(1);
    let more = text(9);
    twice(0) + twice(6) * 10 + twice(7) * 10000 + short(0) + short(1) + short(2) + short(3) + short(30) + held(2) + held(4) + loops(6) + string_len(words) * 1000000 + string_len(more) * 10000000
}
"#;

/// The canonical text shows the choice the compiler checks and runs.
const CANONICAL: &str = r#"module test.letexit;

@id("pair")
record Pair {
    @id("pair.left")
    left: i64,
    @id("pair.right")
    right: i64,
}

@id("find")
fn find(c: i64) -> Option<i64>
{
    if c > 3 { Option<i64>::Some { value: c } } else { Option<i64>::None {} }
}

@id("half")
fn half(c: i64) -> Result<i64, i64>
{
    if c % 2 == 0 { Result<i64, i64>::Ok { value: c / 2 } } else { Result<i64, i64>::Err { error: c } }
}

@id("twice")
fn twice(c: i64) -> i64
{
    match find(c) { Option::Some { value } => { match half(value) { Result::Err { error } => { return error * 10; }, Result::Ok { value: value_1 } => { let other = value_1 + 1; value * 100 + other }, } }, Option::None {} => { return 5; }, }
}

@id("short")
fn short(c: i64) -> i64
{
    match c { 0 => { return 50; }, 1 => { let a = c; return a; }, n => { let v: i64 = { let a = n * 2; a + 1 }; if v > 20 { return 7; } else { if v == 5 { return 8; } else { let mut w = v; w = w + 1; w } } }, }
}

@id("held")
fn held(c: i64) -> i64
{
    let name = string_concat("ab", "c");
    match find(c) { Option::Some { value } => { let n = value * value; let pair = Pair { left: n, right: string_len(name) }; pair.left + pair.right }, _ => { return string_len(name); }, }
}

@id("loops")
fn loops(c: i64) -> i64
{
    let mut i = 0;
    let mut total = 0;
    while i < 10 {
        i = i + 1;
        match find(i) { Option::Some { value: v } => { if v == c { break; } else { let w = v; total = total + w; } 0 }, Option::None {} => { continue; }, };
        0
    }
    total
}

@id("text")
fn text(c: i64) -> string
{
    match find(c) { Option::None {} => { return "none!"; }, Option::Some { value: v } => { if v > 5 { "big" } else { "ok" } }, }
}

@id("let.failure")
fn failure() -> i64
{
    let name = string_concat("ab", "c");
    match find(9) { Option::Some { value } => { let v = 1 / (value - 9); v + string_len(name) }, Option::None {} => { return 1; }, }
}

@id("app.main")
fn main() -> i64
{
    let words = text(1);
    let more = text(9);
    twice(0) + twice(6) * 10 + twice(7) * 10000 + short(0) + short(1) + short(2) + short(3) + short(30) + held(2) + held(4) + loops(6) + string_len(words) * 1000000 + string_len(more) * 10000000
}
"#;

// 5; 604; 70; 50; 1; 8; 8; 7; 3; 19; 9; 5; 3.
const VALUE: i64 = 5 + 6_040 + 700_000 + 50 + 1 + 8 + 8 + 7 + 3 + 19 + 9 + 5_000_000 + 30_000_000;

fn canonical(source: &str) -> String {
    let program = parse(source, Path::new("let-exits.spx"));
    format::canonical(&program.unwrap_or_else(|error| panic!("{error}\n{source}")))
}

fn function(body: &str) -> String {
    format!(
        "module m.a;\n@id(\"m.f\")\nfn f(c: i64, o: Option<i64>) -> i64\n{{\n    {body}\n}}\n@id(\"app.main\")\nfn main() -> i64 {{ 0 }}\n"
    )
}

#[test]
fn a_let_with_leaving_arms_runs_on_every_engine() {
    super::owned_record_outcomes::agrees(SOURCE, "let", VALUE);
}

#[test]
fn canonical_source_shows_the_moved_code_and_is_stable() {
    assert_eq!(canonical(SOURCE), CANONICAL);
    assert_eq!(canonical(CANONICAL), CANONICAL);
}

#[test]
fn moved_code_never_sees_a_name_of_the_pattern() {
    for (body, moved) in [
        // The pattern takes the name of the `let`.
        (
            "let v = match o { Some(n) => n, None => { return 1; }, }; v + c",
            "match o { Some(v) => { v + c }, None => { return 1; }, }",
        ),
        // `n` is used again, so the first one gives way; `n_1` exists already.
        (
            "let n_1 = 2; let v = match o { Some(n) => n + 1, None => { return 1; }, }; let n = v; n + n_1",
            "let n_1 = 2; match o { Some(n_2) => { let v = n_2 + 1; let n = v; n + n_1 }, None => { return 1; }, }",
        ),
        // A guard follows its pattern, and an arm may leave a loop.
        (
            "for i in 0..3 { let d = match i { n if n > 1 => n * 2, _ => { continue; }, }; let n = d; } c",
            "for i in 0..3 { match i { n_1 if n_1 > 1 => { let d = n_1 * 2; let n = d; }, _ => { continue; }, } } c",
        ),
        // A type or `mut` keeps the binding.
        (
            "let mut v: i64 = if let Some(n) = o { n } else { return 1; }; v += 1; v",
            "if let Some(n) = o { let mut v: i64 = n; v += 1; v } else { return 1; }",
        ),
    ] {
        assert_eq!(canonical(&function(body)), canonical(&function(moved)), "{body}");
    }
}

/// Every form outside the rule keeps its tokens and its refusal.
#[test]
fn other_forms_stay_refused() {
    for body in [
        "let v = match c { 0 => { return 5; }, 1 => 2, n => n, }; v",
        "let v = if c == 0 { return 5; } else if c == 1 { 2 } else { c }; v",
        "let v = 1 + match c { 0 => { return 5; }, n => n, }; v",
        "let mut v = 0; v = match c { 0 => { return 5; }, 1 => 2, n => n, }; v",
        "let mut v = 0; v = 1 + match c { 0 => { return 5; }, n => n, }; v",
    ] {
        let source = function(body);
        let errors = parse(&source, Path::new("refused.spx")).map(|program| {
            verify::verify(&program)
                .iter()
                .any(|d| d.severity.is_error())
        });
        assert!(errors.unwrap_or(true), "{body}");
    }
    // A file may name a function `return`.
    let own = "module m.a;\n@id(\"m.r\") fn return(c: i64) -> i64 { c }\n@id(\"app.main\") fn main() -> i64 { let v = match 1 { 0 => return(5), n => n, }; v }\n";
    let own = parse(own, Path::new("own.spx")).unwrap();
    assert!(verify::verify(&own).iter().all(|d| !d.severity.is_error()));
}

/// Beyond the bound the whole block keeps its form, which the parser refuses, so
/// `fmt` never writes a nesting that it cannot read again.
#[test]
fn a_long_chain_is_bounded() {
    let chain = |count: usize| {
        let lets: String = (0..count)
            .map(|at| format!("let v{at} = match c {{ 0 => {{ return 5; }}, n => n + {at}, }};\n"))
            .collect();
        let source = function(&format!("{lets} v{}", count - 1));
        parse(&source, Path::new("chain.spx"))
    };
    assert!(verify::verify(&chain(40).unwrap()).is_empty());
    for count in [61, 5_000] {
        assert_eq!(chain(count).unwrap_err().code, "SPX-P106", "{count}");
    }
}

#[test]
fn comments_of_the_moved_code_are_kept() {
    let source = function(
        "// one\n    let v = match c { // two\n        0 => { return 5; }, // three\n        n => n,\n    };\n    // four\n    v + 1 // five",
    );
    let (program, comments) = parse_with_comments(&source, Path::new("comments.spx")).unwrap();
    let text = format::comments::canonical_with_comments(&program, &comments);
    for comment in ["// one", "// two", "// three", "// four", "// five"] {
        assert_eq!(text.matches(comment).count(), 1, "{text}");
    }
}

/// `let Some(n) = value else { … };` is the `let` with a `match` (#3036).
const LET_ELSE: &str = r#"module test.letelse;

@id("find")
fn find(c: i64) -> Option<i64> {
    if c > 3 { Some(c) } else { None }
}

@id("low")
fn low(c: i64) -> Result<i64, string> {
    if c > 3 { Ok(c) } else { Err("low") }
}

@id("both")
fn both(c: i64) -> i64 {
    let Some(n) = find(c) else { return 1; };
    let Ok(m) = low(n - 1) else {
        if n == 4 { return 2; }
        return 3;
    };
    n * 10 + m
}

@id("letelse.failure")
fn failure() -> i64 {
    let Some(n) = find(5) else { return 1; };
    1 / (n - 5)
}

@id("loops")
fn loops() -> i64 {
    let mut total = 0;
    for c in 0..9 {
        let Some(n) = find(c) else { continue; };
        let Some(_kept) = find(n - 1) else { continue; };
        total += n;
    }
    total
}

@id("app.main")
fn main() -> i64 {
    both(0) + both(4) * 10 + both(5) * 100 + loops() * 10000
}
"#;

#[test]
fn a_let_with_else_goes_on_with_the_payload() {
    let written = LET_ELSE
        .replace(
            "let Some(n) = find(c) else { return 1; };",
            "let n = match find(c) { Some(n) => n, None => { return 1; }, };",
        )
        .replace(
            "let Ok(m) = low(n - 1) else {",
            "let m = match low(n - 1) { Ok(m) => m, Err(_) => {",
        )
        .replace("return 3;\n    };", "return 3;\n    }, };")
        .replace(
            "let Some(n) = find(5) else { return 1; };",
            "let n = match find(5) { Some(n) => n, None => { return 1; }, };",
        )
        .replace(
            "let Some(n) = find(c) else { continue; };",
            "let n = match find(c) { Some(n) => n, None => { continue; }, };",
        )
        .replace(
            "let Some(_kept) = find(n - 1) else { continue; };",
            "let _kept = match find(n - 1) { Some(_kept) => _kept, None => { continue; }, };",
        );
    assert!(!written.contains(") else {\n"), "{written}");
    let text = canonical(LET_ELSE);
    assert_eq!(text, canonical(&written));
    assert_eq!(text, canonical(&text));
    // 1 + 2 * 10 + 54 * 100 + (5 + 6 + 7 + 8) * 10000
    super::owned_record_outcomes::agrees(LET_ELSE, "letelse", 265_421);
}

#[test]
fn a_let_with_else_that_goes_on_is_refused_with_the_form() {
    for (body, message, help) in [
        (
            "let Some(n) = o else { 1 }; n",
            "has to leave",
            "return value;",
        ),
        (
            "let Some(n) = o else { }; n",
            "has to leave",
            "return value;",
        ),
        (
            "let Some(n) = o; n",
            "needs an `else` block",
            "else { return 2; }",
        ),
        (
            "let Some(n) = if c > 1 { o } else { o }; n",
            "needs an `else` block",
            "bind a `match` or an `if` to a name first",
        ),
        (
            "let Some(_) = o else { return 1; }; 0",
            "binds one name",
            "take it apart",
        ),
        (
            "let Some(n) = o else { return 1; } n",
            "expected `;`",
            "else { return 2; };",
        ),
    ] {
        let error = parse(&function(body), Path::new("refused.spx")).unwrap_err();
        assert_eq!(error.code, "SPX-P106", "{body}: {error}");
        assert!(error.message.contains(message), "{body}: {error}");
        let shown = error.help.as_deref().unwrap_or_default();
        assert!(shown.contains(help), "{body}: {error}");
    }
}

/// An assignment takes the value that a `let` takes (#3036).
#[test]
fn an_assignment_with_leaving_arms_stands_in_the_arm_that_goes_on() {
    for (written, explicit) in [
        (
            "let mut v = 0; v = match o { Some(n) => n, None => { return 1; }, }; v + c",
            "let mut v = 0; match o { Some(n) => { v = n; v + c }, None => { return 1; }, }",
        ),
        (
            "let mut v = 0; v += if c > 2 { return 7; } else { c }; v",
            "let mut v = 0; if c > 2 { return 7; } else { v += c; v }",
        ),
        // The arm gives up a name that the code after it uses.
        (
            "let mut v = 0; v = match o { Some(n) => n, None => { return 1; }, }; let n = v; n",
            "let mut v = 0; match o { Some(n_1) => { v = n_1; let n = v; n }, None => { return 1; }, }",
        ),
        (
            "let mut v = 0; for i in 0..c { v += match o { Some(n) => n, None => { break; }, }; } v",
            "let mut v = 0; for i in 0..c { match o { Some(n) => { v += n; }, None => { break; }, } } v",
        ),
        // Without a leaving arm it is the assignment it was.
        (
            "let mut v = 0; v = if c > 2 { 7 } else { c }; v",
            "let mut v = 0; v = if c > 2 { 7 } else { c }; v",
        ),
    ] {
        let text = canonical(&function(written));
        assert_eq!(text, canonical(&function(explicit)), "{written}");
        assert_eq!(text, canonical(&text));
        let program = parse(&text, Path::new("assigned.spx")).unwrap();
        assert!(
            verify::verify(&program)
                .iter()
                .all(|d| !d.severity.is_error()),
            "{text}"
        );
    }
    super::owned_record_outcomes::agrees(ASSIGNED, "assigned", 1_088);
}

const ASSIGNED: &str = r#"module test.assigned;

@id("pair")
record Pair {
    @id("pair.left")
    left: i64,
}

@id("find")
fn find(c: i64) -> Option<i64> {
    if c < 4 { Some(c) } else { None }
}

@id("limit")
fn limit(c: i64) -> i64 {
    let mut limit = 10;
    limit = match find(c) { Some(n) => n * 3, None => { return 1; }, };
    limit
}

@id("field")
fn field(c: i64) -> i64 {
    let mut pair = Pair { left: 1 };
    pair.left = if c > 5 { return 0; } else { c + 80 };
    pair.left
}

@id("sum")
fn sum() -> i64 {
    let mut total = 0;
    for i in 0..9 {
        total += match find(i) { Some(n) => n, None => { break; }, };
    }
    total
}

@id("assigned.failure")
fn failure() -> i64 {
    let mut v = 0;
    v = match find(2) { Some(n) => 1 / (n - 2), None => { return 1; }, };
    v
}

@id("app.main")
fn main() -> i64 {
    limit(2) + limit(9) + field(1) + field(6) + sum() * 1000 / 6
}
"#;
