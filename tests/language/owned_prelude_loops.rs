//! Variants that own a `string`, made, matched and left in loop bodies: each
//! iteration releases the active case of what it made, on every engine.
//! See `docs/OWNED-PRELUDE-STRINGS-V1.md`.

use super::owned_prelude_strings::{
    interpreted, settled_native, settled_toolkit, settled_web_main,
};
use crate::backend_tools::command_available;
use semaprax::{format, graph, hir, parse, verify};
use std::path::Path;

const SOURCE: &str = r#"module test.owned_prelude_loops;

@id("text.make")
fn make(value: i64) -> Result<i64, string>
{
    if value > 0 { Ok(value) } else { Err(string_concat("bad ", string_from_i64(value))) }
}

@id("text.find")
fn find(value: i64) -> Option<string>
{
    if value % 2 == 0 { None } else { Some(string_concat("n", string_from_i64(value * 10))) }
}

@id("text.step")
variant Step {
    @id("text.step.say") Say { @id("text.step.say.text") text: string, },
    @id("text.step.add") Add { @id("text.step.add.by") by: i64, },
    @id("text.step.stop") Stop {},
}

@id("text.plan")
fn plan(value: i64) -> Step
{
    if value == 0 { Step::Say { text: "hello" } } else if value == 3 { Step::Stop {} } else { Step::Add { by: value } }
}

@id("text.weigh")
fn weigh(value: own Result<i64, string>) -> i64
{
    match own value { Ok(number) => number, Err(message) => string_len(message), }
}

@id("text.first-bad")
fn first_bad(limit: i64) -> Result<i64, string>
{
    let mut total = 0;
    for i in 0..limit {
        let held = find(i);
        if i == 3 { return Err("three"); }
        match make(i + 1) { Ok(number) => { total += number; } Err(message) => { return Err(message); } }
    }
    Ok(total)
}

@id("loop.match")
fn matched() -> i64
{
    let mut total = 0;
    for i in -2..3 {
        total += match own make(i) { Ok(number) => number * 100, Err(message) => string_len(message), };
    }
    total
}

@id("loop.bind")
fn bound() -> i64
{
    let mut total = 0;
    for i in 0..4 {
        let found = find(i);
        let unused = find(i + 1);
        if let Some(text) = found { total += string_len(text); }
    }
    total
}

@id("loop.variant")
fn declared() -> i64
{
    let mut total = 0;
    for i in 0..5 {
        match own plan(i) {
            Step::Say { text } => { total += string_len(text); }
            Step::Add { by } => { total += by * 10; }
            Step::Stop {} => { total += 1000; }
        }
    }
    total
}

@id("loop.build")
fn built() -> i64
{
    let mut total = 0;
    for i in 0..3 {
        let kept: Result<i64, string> = Err(string_from_i64(i * 5));
        let given: Result<i64, string> = if i == 1 { Ok(50) } else { Err("none") };
        total += weigh(kept) + weigh(given);
    }
    total
}

@id("loop.nested")
fn nested() -> i64
{
    let outer = find(5);
    let mut total = 0;
    for i in 0..3 {
        let row = make(i);
        for j in 0..2 {
            match own find(i + j) { Some(text) => { total += string_len(text); } None => { total += 100; } }
        }
        total += weigh(row);
    }
    total + match own outer { Some(text) => string_len(text), None => 0, }
}

@id("loop.fail")
fn failed() -> i64
{
    let mut total = 0;
    for i in 0..4 {
        let held = find(i + 1);
        total += match own make(1 - i) { Ok(number) => number, Err(message) => 1 / (string_len(message) - 5), };
    }
    total
}

@id("condition.match")
fn matched_condition() -> i64
{
    let mut i = 0;
    while match own make(3 - i) { Ok(number) => number > 0, Err(message) => string_len(message) > 90, } {
        i += 1;
    }
    i
}

@id("condition.text")
fn text_condition() -> i64
{
    let held = find(1);
    let mut i = 0;
    while i < 9 && match own find(i) { Some(text) => string_len(string_concat(text, "!")) < 5, None => i < 4, } {
        i += 1;
    }
    i
}

@id("condition.fail")
fn failed_condition() -> i64
{
    let held = find(1);
    let mut i = 0;
    while match own make(1 - i) { Ok(number) => number > 0, Err(message) => 1 / (string_len(message) - 5) > 0, } {
        i += 1;
    }
    i
}

@id("exit.leave")
fn leave() -> i64
{
    weigh(first_bad(3)) * 100 + weigh(first_bad(9))
}

@id("exit.skip")
fn skip() -> i64
{
    let mut total = 0;
    for i in -1..9 {
        let held = find(i);
        let read = make(i);
        let Ok(number) = read else { continue; };
        if number == 4 { break; }
        total += number;
    }
    total
}

@id("app.main")
fn main() -> i64
{
    matched() + bound() + declared() + built() + nested() + matched_condition() + text_condition() + leave() + skip()
}
"#;

/// Every case and its one observation on every engine.
const CASES: &[(&str, &str)] = &[
    ("loop.match", "ok|317"),
    // One value is matched and one is only released by the iteration.
    ("loop.bind", "ok|6"),
    ("loop.variant", "ok|1075"),
    ("loop.build", "ok|62"),
    ("loop.nested", "ok|320"),
    // The second iteration fails while it owns another value.
    ("loop.fail", "semaprax.arithmetic.v1|4"),
    // A condition releases its value before it decides, also in a lazy
    // operand and when an arm makes a `string` of its own.
    ("condition.match", "ok|3"),
    ("condition.text", "ok|4"),
    ("condition.fail", "semaprax.arithmetic.v1|4"),
    // `return`, `continue` and `break` leave with values of the iteration live.
    ("exit.leave", "ok|605"),
    ("exit.skip", "ok|6"),
    ("app.main", "ok|2398"),
];

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("owned-prelude-loops.spx")).unwrap()
}

#[test]
fn owned_variants_in_loops_round_trip_in_source_and_graph() {
    let short = program(SOURCE);
    let errors = verify::verify(&short);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&short);
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&short).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    hir::validate(&hir::resolve(&short).unwrap()).unwrap();
}

#[test]
fn owned_variants_in_loops_run_on_the_interpreter() {
    interpreted(SOURCE, CASES);
}

#[test]
fn native_c_releases_the_active_case_of_every_iteration_once() {
    settled_native(SOURCE, CASES);
}

#[test]
fn wasm_text_toolkit_settles_the_active_case_of_every_iteration() {
    settled_toolkit(SOURCE, CASES);
}

#[test]
fn default_web_package_settles_the_active_case_of_every_iteration() {
    if !command_available("node") {
        return;
    }
    let (head, main) = SOURCE.split_once("@id(\"app.main\")").unwrap();
    assert_eq!(settled_web_main(&program(SOURCE)), "ok|2398", "{main}");
    for function in ["failed", "failed_condition"] {
        let failing = format!("{head}@id(\"app.main\")\nfn main() -> i64 {{ {function}() }}\n");
        assert_eq!(
            settled_web_main(&program(&failing)),
            "semaprax.arithmetic.v1|4",
            "{function}"
        );
    }
}

#[test]
fn an_outer_value_and_other_payloads_stay_refused_in_loops() {
    let helpers = SOURCE.split_once("@id(\"text.weigh\")").unwrap().0;
    for (body, code) in [
        // The first iteration would give the value away.
        ("let held = make(1); for i in 0..2 { total += match own held { Ok(n) => n, Err(e) => 1, }; }", "SPX-T252"),
        ("let held = make(1); for i in 0..2 { let moved = held; }", "SPX-T252"),
        ("let held = make(1); while match own held { Ok(n) => n > 0, Err(e) => false, } { total += 1; }", "SPX-T252"),
        // A `Bytes` payload and replacement.
        ("for i in 0..2 { let none = Option<Bytes>::None {}; }", "SPX-T252"),
        ("let mut held = make(1); for i in 0..2 { held = make(i); }", "SPX-U105"),
    ] {
        let source = format!(
            "{helpers}@id(\"app.main\")\nfn main() -> i64 {{ let mut total = 0; {body} total }}\n"
        );
        let parsed = program(&source);
        let errors = verify::verify(&parsed);
        assert!(
            errors.iter().any(|error| error.code == code),
            "{code}: {body}\n{errors:?}"
        );
        assert!(hir::resolve(&parsed).is_err(), "{body}");
    }
    // A borrowing match reads a value of before the loop, of the prelude and
    // declared, and gives nothing away. NOT RUN where it was written.
    for body in [
        "let held = make(1); for i in 0..2 { total += match borrow held { Ok(n) => n, Err(e) => 1, }; }",
        "let held = plan(1); for i in 0..2 { total += match borrow held { Step::Say { text } => 5, Step::Add { by } => by, Step::Stop {} => 0, }; }",
    ] {
        let source = format!(
            "{helpers}@id(\"app.main\")\nfn main() -> i64 {{ let mut total = 0; {body} total }}\n"
        );
        let parsed = program(&source);
        let errors = verify::verify(&parsed);
        assert!(
            errors.iter().all(|error| !error.severity.is_error()),
            "{body}\n{errors:?}"
        );
        hir::validate(&hir::resolve(&parsed).unwrap()).unwrap();
    }
}

/// Two owned variants whose identities do not sort in the order in which they
/// were made: one of the function, one of an outer loop. A join orders them by
/// identity, which every loop form, guard and condition here has to allow.
const ORDERS: &str = r#"module test.owned_prelude_orders;

@id("text.make")
fn make(value: i64) -> Result<i64, string>
{
    if value > 0 { Ok(value) } else { Err(string_concat("bad ", string_from_i64(value))) }
}

@id("text.find")
fn find(value: i64) -> Option<string>
{
    if value % 2 == 0 { None } else { Some(string_concat("n", string_from_i64(value * 10))) }
}

@id("text.step")
variant Step {
    @id("text.step.say") Say { @id("text.step.say.text") text: string, },
    @id("text.step.add") Add { @id("text.step.add.by") by: i64, },
    @id("text.step.stop") Stop {},
}

@id("text.plan")
fn plan(value: i64) -> Step
{
    if value == 0 { Step::Say { text: "hello" } } else if value == 3 { Step::Stop {} } else { Step::Add { by: value } }
}

@id("text.weigh")
fn weigh(value: own Result<i64, string>) -> i64
{
    match own value { Ok(number) => number, Err(message) => string_len(message), }
}

@id("text.first-bad")
fn first_bad(limit: i64) -> Result<i64, string>
{
    let mut total = 0;
    for i in 0..limit {
        let held = find(i);
        if i == 3 { return Err("three"); }
        match make(i + 1) { Ok(number) => { total += number; } Err(message) => { return Err(message); } }
    }
    Ok(total)
}

@id("text.half")
fn half(value: i64) -> Option<i64>
{
    if value % 2 == 0 { Some(value / 2) } else { None }
}

@id("order.if")
fn order_if() -> i64
{
    let outer = find(5);
    let mut total = 0;
    for q in 0..2 {
        let row = make(q);
        for i in 0..3 { if i > 1 { total += 1; } else { total += 10; } }
        total += weigh(row);
    }
    total + match own outer { Some(text) => string_len(text), None => 0, }
}

@id("order.scalar")
fn order_scalar() -> i64
{
    let outer = find(5);
    let mut total = 0;
    for q in 0..2 {
        let row = make(q);
        for i in 0..3 { total += match i { 0 => 1, k if k > 1 && total > 0 => 20, _ => 300, }; }
        total += weigh(row);
    }
    total + match own outer { Some(text) => string_len(text), None => 0, }
}

@id("order.option")
fn order_option() -> i64
{
    let outer = find(5);
    let mut total = 0;
    for q in 0..2 {
        let row = make(q);
        for i in 0..4 { total += match half(i) { Some(h) if h > 0 && total > 1 => h, Some(_) => 5, None => 7, }; }
        total += weigh(row);
    }
    total + match own outer { Some(text) => string_len(text), None => 0, }
}

@id("order.condition")
fn order_condition() -> i64
{
    let outer = find(5);
    let mut total = 0;
    for q in 0..2 {
        let row = make(q);
        let mut i = 0;
        while i < 5 && total < 40 { i += 1; total += i; }
        total += weigh(row);
    }
    total + match own outer { Some(text) => string_len(text), None => 0, }
}

@id("order.skip")
fn order_skip() -> i64
{
    let outer = find(5);
    let mut total = 0;
    for q in 0..2 {
        let row = make(q);
        for i in 0..6 {
            if i > 0 { total += 1; } else { total += 2; }
            if i == 2 { continue; }
            total += i * 10;
        }
        total += weigh(row);
    }
    total + match own outer { Some(text) => string_len(text), None => 0, }
}

@id("order.stop")
fn order_stop() -> i64
{
    let outer = find(5);
    let mut total = 0;
    for q in 0..2 {
        let row = make(q);
        for i in 0..6 {
            if i > 0 { total += 1; } else { total += 2; }
            if i == 3 { break; }
            total += i * 10;
        }
        total += weigh(row);
    }
    total + match own outer { Some(text) => string_len(text), None => 0, }
}

@id("order.leave")
fn order_leave() -> i64
{
    let outer = find(5);
    let mut total = 0;
    for q in 0..2 {
        let row = make(q);
        for i in 0..6 {
            if i > 0 { total += 1; } else { total += 2; }
            if total > 90 { return total + weigh(row); }
            total += i * 10;
        }
        total += weigh(row);
    }
    total + match own outer { Some(text) => string_len(text), None => 0, }
}

@id("order.fail")
fn order_fail() -> i64
{
    let outer = find(5);
    let mut total = 0;
    for q in 0..2 {
        let row = make(q);
        for i in 0..3 { if i > 0 { total += 1; } else { total += 2; }
            total += 6 / (2 - i); }
        total += weigh(row);
    }
    total + match own outer { Some(text) => string_len(text), None => 0, }
}

@id("app.main")
fn main() -> i64
{
    order_if() + order_scalar() + order_option() + order_condition() + order_skip() + order_stop() + order_leave()
}
"#;

/// The values are those of the same bodies with every owner one scope deeper,
/// where the identities sort as they were made.
const ORDER_CASES: &[(&str, &str)] = &[
    ("order.if", "ok|51"),
    ("order.scalar", "ok|651"),
    ("order.option", "ok|49"),
    ("order.condition", "ok|39"),
    ("order.skip", "ok|283"),
    ("order.stop", "ok|79"),
    ("order.leave", "ok|112"),
    ("order.fail", "semaprax.arithmetic.v1|4"),
    ("app.main", "ok|1264"),
];

#[test]
fn branches_beside_owned_variants_of_two_scopes_run_on_every_engine() {
    interpreted(ORDERS, ORDER_CASES);
    settled_native(ORDERS, ORDER_CASES);
    settled_toolkit(ORDERS, ORDER_CASES);
    if command_available("node") {
        assert_eq!(settled_web_main(&program(ORDERS)), "ok|1264");
    }
}
