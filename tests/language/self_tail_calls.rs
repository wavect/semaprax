//! Direct self tail calls run without the 256-frame limit on every engine.

use crate::backend_tools::command_available;
use crate::probes::{assert_native_main_exit_at_o0_o2, run_cli, verify_web};
use semaprax::{codegen, format, graph, parse, verify};
use std::path::Path;

/// Each function recurses thousands of times. `fib` exchanges its parameters,
/// `scan` calls itself out of a loop and `early` checks `requires` each time.
const DEEP: &str = r#"module test.self_tail;

@id("tail.fib")
fn fib(n: i64, a: i64, b: i64) -> i64
{
    if n == 0 { a } else { fib(n - 1, b, (a + b) % 1000007) }
}

@id("tail.even")
fn even(n: i64) -> bool
{
    n == 0 || n % 2 == 0 && even(n - 2)
}

@id("tail.route")
fn route(n: i64, flag: bool) -> i64
{
    match n {
        0 => if flag { 1 } else { 2 },
        m if m > 0 => route(m - 1, !flag),
        _ => -1,
    }
}

@id("tail.scan")
fn scan(n: i64, total: i64) -> i64
{
    if n == 0 { return total; }
    let mut i = 0;
    while i < 3 {
        i = i + 1;
        if i == 2 { return scan(n - 1, total + i); }
    }
    0
}

@id("tail.early")
fn early(n: usize, x: u8, f: f64, c: char) -> f64
    requires n <= 5000usize
{
    if n == 0usize { return if x == 7u8 && c == 'z' { f } else { 0.0 }; }
    let next = n - 1usize;
    early(next, 7u8, f + 0.5, 'z')
}

@id("main")
fn main() -> i64
{
    let a = fib(3000, 0, 1);
    let b = if even(4000) && !even(4001) { 1 } else { 0 };
    let c = route(3001, true) * 10;
    let d = scan(2000, 0) * 100;
    let e = i64_from_f64(early(3000usize, 0u8, 0.0, 'a')) * 1000000;
    a + b * 1000007 + c + d + e
}
"#;

/// A record anywhere selects the aggregate Core Wasm emitter.
const RECORD: &str = r#"
@id("tail.Pair")
record Pair {
    @id("tail.Pair.left") left: i64,
}

@id("tail.pair")
fn pair() -> i64
{
    let value = Pair { left: 3 };
    value.left
}
"#;

fn expected() -> String {
    let (mut a, mut b) = (0i64, 1i64);
    for _ in 0..3000 {
        (a, b) = (b, (a + b) % 1_000_007);
    }
    (a + 1_000_007 + 20 + 4000 * 100 + 1500 * 1_000_000).to_string()
}

fn program(source: &str) -> semaprax::ast::Program {
    let program = parse(source, Path::new("self-tail.spx")).unwrap();
    let errors = verify::verify(&program);
    assert!(errors.is_empty(), "{errors:?}\n{source}");
    program
}

fn assert_web(source: &str, expectation: &str) {
    if !command_available("node") {
        return;
    }
    let output = verify_web(&program(source), &[expectation]);
    assert!(
        output.status.success(),
        "{}\n{source}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn deep_self_tail_calls_agree_on_every_engine() {
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = run_cli(DEEP, "self-tail", native);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            expected(),
            "native={native}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    // Both optimization levels, with compiler warnings as errors.
    if command_available("clang") {
        let source = DEEP.replace(r#"@id("main")"#, r#"@id("app.main")"#);
        let generated = codegen::emit_c(&program(&source)).unwrap();
        let result = expected().parse::<i64>().unwrap();
        let exit = if cfg!(windows) { result } else { result & 0xff };
        assert_native_main_exit_at_o0_o2(&generated, "self-tail", exit as i32);
    }
    assert_web(DEEP, &expected());
    assert_web(&format!("{DEEP}{RECORD}"), &expected());
}

#[test]
fn self_tail_calls_stay_calls_in_source_and_graph() {
    let authored = program(DEEP);
    let canonical = format::canonical(&authored);
    assert!(canonical.contains("fib(n - 1, b, (a + b) % 1000007)"));
    let graph_json = graph::to_json(&authored).unwrap();
    assert!(
        graph_json.contains(r#""callee":"tail.fib""#),
        "{graph_json}"
    );
    assert_eq!(graph::to_json(&program(&canonical)).unwrap(), graph_json);
}

fn one(body: &str) -> String {
    format!("module test.t;\n{body}\n")
}

/// Iteration 4960 passes `n == 40`, far past the old limit.
#[test]
fn requires_is_checked_on_every_restarted_call() {
    let source = one(
        r#"@id("t.down") fn down(n: i64) -> i64 requires n != 40 { if n == 0 { 7 } else { down(n - 1) } }
@id("main") fn main() -> i64 { down(5000) }"#,
    );
    program(&source);
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = run_cli(&source, "self-tail-requires", native);
        let error = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(!output.status.success());
        assert!(error.contains("requires"), "native={native}: {error}");
    }
    assert_web(&source, "error:contract failure");
    assert_web(&format!("{source}{RECORD}"), "error:contract failure");
}

#[test]
fn step_budget_stops_an_endless_self_tail_call() {
    let source = one(r#"@id("t.spin") fn spin(n: i64) -> i64 { spin(n) }
@id("main") fn main() -> i64 { spin(1) }"#);
    let output = run_cli(&source, "self-tail-spin", false);
    let error = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(error.contains("exhausted its step budget"), "{error}");
}

/// Work after the call, `ensures`, an owned value and mutual recursion keep
/// the limit on every engine, and the failure names the alternatives.
#[test]
fn other_recursion_keeps_the_frame_limit_with_help() {
    for body in [
        r#"@id("t.f") fn f(n: i64) -> i64 { if n == 0 { 0 } else { 1 + f(n - 1) } }"#,
        r#"@id("t.f") fn f(n: i64) -> i64 ensures result == 0 { if n == 0 { 0 } else { f(n - 1) } }"#,
        r#"@id("t.f") fn f(n: i64) -> i64 { let text = "ab"; if n == 0 { string_len(text) } else { f(n - 1) } }"#,
        r#"@id("t.g") fn g(n: i64) -> i64 { f(n) }
@id("t.f") fn f(n: i64) -> i64 { if n == 0 { 0 } else { g(n - 1) } }"#,
    ] {
        let source = one(&format!(
            "{body}\n@id(\"main\") fn main() -> i64 {{ f(1000) }}"
        ));
        program(&source);
        for native in [false, true] {
            if native && !command_available("clang") {
                continue;
            }
            let output = run_cli(&source, "self-tail-limit", native);
            let error = String::from_utf8_lossy(&output.stderr).into_owned();
            assert!(!output.status.success(), "native={native}\n{source}");
            assert!(error.contains("256"), "native={native}: {error}");
            assert!(
                error.contains("tail position") && error.contains("`while` loop"),
                "native={native}: {error}"
            );
        }
        // The Web host's own String limit stops the owned value earlier.
        if !source.contains("string_len") {
            assert_web(&source, "error:call-depth");
            assert_web(&format!("{source}{RECORD}"), "error:call-depth");
        }
    }
}
