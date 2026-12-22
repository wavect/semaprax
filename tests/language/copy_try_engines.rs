//! Copy postfix `?` (#2854): one corpus, evaluated by the reference
//! interpreter, native C11 and Core Wasm. The interpreter re-derives the
//! verifier's `i64`/`bool` profile, so each case pins the value and any
//! selected failure on all three engines.

use crate::backend_tools::command_available;
use crate::probes::{checked_scalar_wasm, interpret_main, native_cli};
use semaprax::{format, parse, verify};
use std::path::Path;

const CORPUS: &str = r#"module test.copy_try;

@id("try.point")
record Point {
    @id("try.point.x")
    x: i64,
    @id("try.point.y")
    y: i64,
}

@id("try.half")
fn half(n: i64) -> Result<i64, i64>
{
    if n % 2 == 0 {
        Result<i64, i64>::Ok { value: n / 2 }
    } else {
        Result<i64, i64>::Err { error: n }
    }
}

@id("try.quarter")
fn quarter(n: i64) -> Result<i64, i64>
{
    let h = half(n)?;
    let q = half(h)?;
    Result<i64, i64>::Ok { value: q }
}

@id("try.eighth")
fn eighth(n: i64) -> Result<bool, i64>
{
    Result<bool, i64>::Ok { value: half(half(half(n)?)?)? > 0 }
}

@id("try.order")
fn order(a: i64, b: i64) -> Result<i64, i64>
{
    Result<i64, i64>::Ok { value: half(a)? * 100 + half(b)? }
}

@id("try.skipped")
fn skipped(n: i64, zero: i64) -> Result<i64, i64>
{
    Result<i64, i64>::Ok { value: half(n)? + 1 / zero }
}

@id("try.reuse")
fn reuse(n: i64) -> Result<i64, i64>
{
    let kept = half(n);
    let first = kept?;
    let again = match kept {
        Result::Ok { value } => value,
        Result::Err { error } => 0 - error,
    };
    Result<i64, i64>::Ok { value: first * 10 + again }
}

@id("try.branches")
fn branches(n: i64, pick: i64) -> Result<i64, i64>
{
    let chosen = if pick == 0 { half(n)? } else { match pick { 1 => quarter(n)?, _ => 7, } };
    let point = Point { x: half(chosen)?, y: 1 };
    Result<i64, i64>::Ok { value: point.x * 10 + point.y }
}

@id("try.after_exit")
fn after_exit(n: i64) -> Result<i64, i64>
    ensures n < 100
{
    if n < 0 {
        return Result<i64, i64>::Err { error: 0 - 1 };
    }
    let mut i = 0;
    while true {
        if i == 3 {
            break;
        }
        i = i + 1;
        0
    }
    let h = half(n)?;
    if h == 0 {
        return Result<i64, i64>::Ok { value: 50 };
    }
    Result<i64, i64>::Ok { value: h + i + half(h)? }
}

@id("try.mixed")
fn mixed(n: i64) -> Result<i64, i64>
{
    let mut x = n;
    if n > 10 {
        if n > 20 {
            return Result<i64, i64>::Ok { value: n };
        }
        x = half(n)?;
    }
    x = half(x)?;
    let mut i = 0;
    while i < 5 {
        i = i + 1;
        if i == 2 {
            continue;
        }
        x = x + 1;
        0
    }
    let z = { let w = half(x)?; w + 1 };
    Result<i64, i64>::Ok { value: z }
}

@id("try.pair")
fn pair(a: Result<i64, bool>, b: Result<bool, bool>) -> Result<i64, bool>
{
    let x = a?;
    Result<i64, bool>::Ok { value: if b? { x } else { 0 - x } }
}

@id("try.flat")
fn flat(outcome: Result<i64, bool>) -> i64
{
    match outcome {
        Result::Ok { value } => value,
        Result::Err { error } => if error { 0 - 1 } else { 0 - 2 },
    }
}

@id("try.folded")
fn folded(limit: i64) -> i64
{
    let mut i = 0;
    let mut total = 0;
    while i < limit {
        total = total * 3 + match quarter(i) {
            Result::Ok { value } => value + 1,
            Result::Err { error } => 0 - error,
        };
        i = i + 1;
        0
    }
    total
}

@id("try.guarded")
fn guarded(n: i64) -> Result<i64, i64>
    requires n > 0 - 100
    ensures match result {
        Result::Ok { value } => value >= 0,
        Result::Err { error } => error < 50,
    }
{
    let h = half(n)?;
    Result<i64, i64>::Ok { value: h }
}

@id("try.show")
fn show(outcome: Result<i64, i64>) -> i64
{
    match outcome {
        Result::Ok { value } => value,
        Result::Err { error } => 0 - 1000 - error,
    }
}

@id("try.find")
fn find(n: i64) -> Option<i64>
{
    if n > 0 { Option<i64>::Some { value: n * 2 } } else { Option<i64>::None {} }
}

// Each `return` follows a loop exit, so it stays a structured exit whose
// block has no normal end; every `?` in it leaves one or two blocks.
@id("try.early")
fn early(n: i64, pick: i64) -> Result<i64, i64>
    ensures n < 100
{
    let mut i = 0;
    while i < 5 {
        i = i + 1;
        if i == pick {
            return Result<i64, i64>::Ok { value: 0 - i };
        }
        0
    }
    if pick == 6 {
        return Result<i64, i64>::Ok { value: half(n)? * 10 + half(n + 2)? };
    }
    if pick == 7 {
        if n < 0 {
            return half(half(n)?);
        } else {
            let h = half(n)?;
            return Result<i64, i64>::Ok { value: h + half(h)? };
        }
    }
    Result<i64, i64>::Ok { value: i }
}

@id("try.early_option")
fn early_option(n: i64, stop: i64) -> Option<i64>
{
    let mut i = 0;
    while i < 5 {
        i = i + 1;
        if i == stop {
            return Option<i64>::Some { value: i };
        }
        0
    }
    if n != 7 {
        return Option<i64>::Some { value: find(find(n)?)? };
    }
    Option<i64>::None {}
}

@id("try.found")
fn found(a: i64, b: i64) -> Option<bool>
    ensures a < 100
{
    let both = find(a)? + find(find(b)?)?;
    Option<bool>::Some { value: both > 10 }
}
"#;

/// `string_to_i64` produces the interpreter's compact `Option<i64>`. Its owned
/// operand needs the String-settling Wasm host, so these functions stay out of
/// the shared corpus and compare the interpreter with native only.
const TEXT: &str = r#"
@id("try.read")
fn read(good: bool) -> Option<i64>
{
    if good { string_to_i64("41") } else { string_to_i64("4x") }
}

@id("try.parsed")
fn parsed(good: bool) -> Option<i64>
{
    let n = read(good)?;
    Option<i64>::Some { value: n + 1 }
}
"#;

/// The corpus with `app.main` evaluating exactly `expression`.
fn program(expression: &str) -> String {
    format!("{CORPUS}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {expression}\n}}\n")
}

/// Interpreter, native and Wasm all return `expected`.
fn agree(expression: &str, expected: i64) {
    engines_return(&program(expression), expression, expected);
}

/// Interpreter, native and Wasm all return `expected` from `app.main`.
pub(super) fn engines_return(source: &str, expression: &str, expected: i64) {
    let expected = expected.to_string();
    let outcome = interpret_main(source, expression)["payload"]["outcome"].clone();
    assert_eq!(outcome["kind"], "returned", "{expression}: {outcome}");
    assert_eq!(outcome["value"], expected.as_str(), "{expression}");
    if command_available("clang") {
        let (success, stdout, stderr) = native_cli(source, expression);
        assert!(success, "{expression}: {stderr}");
        assert_eq!(stdout, expected, "{expression}");
    }
    if let Some(stdout) = checked_scalar_wasm(source, expression, "copy-try.spx") {
        assert_eq!(stdout, expected, "{expression}");
    }
}

#[test]
fn a_parsed_option_propagates_like_native() {
    for (good, expected) in [("true", "42"), ("false", "-1")] {
        let source = program(&format!(
            "match parsed({good}) {{ Option::Some {{ value }} => value, Option::None {{}} => 0 - 1, }}"
        ))
        .replace("@id(\"app.main\")", &format!("{TEXT}\n@id(\"app.main\")"));
        let outcome = interpret_main(&source, good)["payload"]["outcome"].clone();
        assert_eq!(outcome["value"], expected, "{outcome}");
        if command_available("clang") {
            let (success, stdout, stderr) = native_cli(&source, good);
            assert!(success, "{stderr}");
            assert_eq!(stdout, expected);
        }
    }
}

/// `found` rendered as one integer: `true`, `false`, or absent.
fn found(a: i64, b: i64) -> String {
    format!(
        "match found({a}, {b}) {{ Option::Some {{ value }} => if value {{ 1 }} else {{ 0 }}, \
         Option::None {{}} => 2, }}"
    )
}

#[test]
fn success_and_early_return_agree_on_every_engine() {
    agree("show(quarter(12))", 3);
    agree("show(quarter(6))", -1003);
    agree("show(quarter(5))", -1005);
    // The success payload type may change; the residual keeps its error.
    let eighth = |n: i64| {
        format!(
            "match eighth({n}) {{ Result::Ok {{ value }} => if value {{ 1 }} else {{ 0 }}, \
             Result::Err {{ error }} => 0 - error, }}"
        )
    };
    agree(&eighth(16), 1);
    agree(&eighth(12), -3);
    let pair = |second: &str| {
        format!("flat(pair(Result<i64, bool>::Ok {{ value: 5 }}, Result<bool, bool>::{second}))")
    };
    agree(&pair("Ok { value: false }"), -5);
    agree(&pair("Err { error: true }"), -1);
    agree(&pair("Err { error: false }"), -2);
    agree(&found(1, 1), 0);
    agree(&found(5, 1), 1);
    agree(&found(5, 0), 2);
}

#[test]
fn operands_run_left_to_right_and_the_first_residual_wins() {
    agree("show(order(4, 6))", 203);
    agree("show(order(3, 5))", -1003);
    agree("show(order(4, 5))", -1005);
    // An early return skips the later division by zero.
    agree("show(skipped(3, 0))", -1003);
    // A named Copy carrier stays readable after `?`.
    agree("show(reuse(8))", 44);
    agree("show(reuse(7))", -1007);
}

#[test]
fn nested_positions_and_lexical_exits_agree() {
    agree("show(branches(16, 0))", 41);
    agree("show(branches(16, 1))", 21);
    agree("show(branches(9, 2))", -1007);
    agree("show(branches(6, 1))", -1003);
    agree("show(after_exit(0 - 4))", -999);
    agree("show(after_exit(0))", 50);
    agree("show(after_exit(8))", 9);
    agree("show(after_exit(6))", -1003);
    // `?` before and after returns, a `continue` and nested blocks.
    agree("show(mixed(24))", 24);
    agree("show(mixed(12))", -1007);
    agree("show(mixed(13))", -1013);
    agree("show(mixed(8))", 5);
    agree("show(mixed(3))", -1003);
    // Every iteration calls a function that may return early.
    agree("folded(9)", 2898);
}

#[test]
fn an_early_return_value_may_propagate() {
    agree("show(early(8, 3))", -3);
    agree("show(early(8, 6))", 45);
    agree("show(early(7, 6))", -1007);
    agree("show(early(8, 7))", 6);
    agree("show(early(6, 7))", -1003);
    agree("show(early(5, 7))", -1005);
    agree("show(early(0 - 8, 7))", -2);
    agree("show(early(0 - 7, 7))", -993);
    agree("show(early(0 - 6, 7))", -997);
    agree("show(early(7, 9))", 5);
    let seen = |call: &str| {
        format!(
            "match early_option({call}) {{ Option::Some {{ value }} => value, \
             Option::None {{}} => 0 - 1, }}"
        )
    };
    agree(&seen("3, 2"), 2);
    agree(&seen("3, 9"), 12);
    agree(&seen("0, 9"), -1);
    agree(&seen("7, 9"), -1);
}

/// Interpreter and native select the same failure.
fn fail_alike(expression: &str, domain: &str, code: u64, native: &str) {
    engines_fail(&program(expression), expression, domain, code, native);
}

/// Interpreter and native select the same failure from `app.main`.
pub(super) fn engines_fail(source: &str, expression: &str, domain: &str, code: u64, native: &str) {
    let outcome = interpret_main(source, expression)["payload"]["outcome"].clone();
    assert_eq!(outcome["kind"], "failed", "{expression}: {outcome}");
    assert_eq!(outcome["status"]["domain_id"], domain, "{expression}");
    assert_eq!(outcome["status"]["code"], code, "{expression}");
    if command_available("clang") {
        let (success, _, stderr) = native_cli(source, expression);
        assert!(!success, "{expression}");
        assert!(stderr.contains(native), "{expression}: {stderr}");
    }
}

#[test]
fn failures_and_postconditions_on_the_residual_agree() {
    const CONTRACT: &str = "semaprax.contract.v1";
    // The operand succeeds, so the later division runs.
    fail_alike(
        "show(skipped(4, 0))",
        "semaprax.arithmetic.v1",
        4,
        "invalid division",
    );
    agree("show(guarded(8))", 4);
    agree("show(guarded(49))", -1049);
    for (expression, code, clause) in [
        // `ensures` checks an early `Err` and `None`, not only completion.
        ("show(guarded(51))", 2, "in try.guarded"),
        ("show(after_exit(101))", 2, "ensures n < 100"),
        ("show(early(101, 6))", 2, "ensures n < 100"),
        ("show(early(100, 7))", 2, "ensures n < 100"),
        (found(100, 0).as_str(), 2, "ensures a < 100"),
        ("show(guarded(0 - 100))", 1, "requires n > 0 - 100"),
    ] {
        fail_alike(expression, CONTRACT, code, clause);
        let source = program(expression);
        if let Some(stdout) = checked_scalar_wasm(&source, expression, "copy-try.spx") {
            assert_eq!(stdout, "contract-failure", "{expression}");
        }
    }
}

/// Error codes and messages from the ordinary verifier.
fn refusals(function: &str) -> Vec<(&'static str, String)> {
    let source = program("0").replace(
        "@id(\"app.main\")",
        &format!("{function}\n@id(\"app.main\")"),
    );
    let program = parse(&source, Path::new("copy-try-refused.spx")).unwrap();
    verify::verify(&program)
        .into_iter()
        .filter(|diagnostic| diagnostic.severity.is_error())
        .map(|diagnostic| (diagnostic.code, diagnostic.message.into_owned()))
        .collect()
}

#[test]
fn shapes_outside_the_copy_profile_stay_refused() {
    let looped = refusals(
        "@id(\"no.loop\") fn looped(n: i64) -> Result<i64, i64> {
            let mut i = 0;
            while i < n { i = i + half(2)?; 0 }
            Result<i64, i64>::Ok { value: i }
        }",
    );
    assert!(
        looped.iter().any(|(code, message)| *code == "SPX-T252"
            && message.contains("`?` propagation is not yet admitted in while bodies")),
        "{looped:?}"
    );
    let live = refusals(
        "@id(\"no.live\") fn live(text: string, n: i64) -> Result<i64, i64> {
            let h = half(n)?;
            Result<i64, i64>::Ok { value: h + string_len(text) }
        }",
    );
    assert_eq!(live[0].0, "SPX-T218", "{live:?}");
    let narrow = refusals(
        "@id(\"no.narrow\") fn narrow(value: Option<u8>) -> Option<u8> {
            let byte = value?;
            Option<u8>::Some { value: byte }
        }",
    );
    assert!(
        narrow.iter().any(|(code, _)| *code == "SPX-T218"),
        "{narrow:?}"
    );
    let crossed = refusals(
        "@id(\"no.crossed\") fn crossed(n: i64) -> Option<i64> {
            let h = half(n)?;
            Option<i64>::Some { value: h }
        }",
    );
    assert_eq!(crossed[0].0, "SPX-T218", "{crossed:?}");
}

#[test]
fn the_selected_interpreter_boundary_stays_scalar() {
    use semaprax::interpreter::{interpret, InterpreterOptions};
    let path = crate::temp_source::write_named("copy-try.spx", &program("0"));
    let errors = interpret(
        &path,
        "try.quarter",
        &["4".to_owned()],
        &InterpreterOptions::default(),
    )
    .unwrap_err();
    assert_eq!(errors[0].code, "SPX-F102");
    assert!(
        errors[0].message.contains("unsupported_result_type"),
        "{errors:?}"
    );
}

#[test]
fn run_uses_the_interpreter_without_a_native_toolchain() {
    let output = crate::probes::run_cli(&program("show(quarter(12))"), "copy-try-run", false);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "3");
}

#[test]
fn the_corpus_formats_canonically() {
    let source = program("0");
    let parsed = parse(&source, Path::new("copy-try.spx")).unwrap();
    let canonical = format::canonical(&parsed);
    let reparsed = parse(&canonical, Path::new("copy-try.spx")).unwrap();
    assert_eq!(canonical, format::canonical(&reparsed));
    assert!(canonical.contains("half(half(half(n)?)?)? > 0"));
}
