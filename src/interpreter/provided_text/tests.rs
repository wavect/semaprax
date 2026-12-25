use super::*;
use std::cell::Cell;

thread_local! {
    /// Calls that the operation answered.
    pub(super) static TAKEN: Cell<usize> = const { Cell::new(0) };
}

/// The outcome, the steps, and how many calls took the operation.
fn run(body: &str, budget: usize) -> (Result<Value, String>, usize, usize) {
    run_within(body, budget, Utf8MaterializationBudget::UnlimitedLegacy)
}

/// A counted text budget is watched, so every function runs its source.
fn run_within(
    body: &str,
    budget: usize,
    texts: Utf8MaterializationBudget,
) -> (Result<Value, String>, usize, usize) {
    let source =
        format!("module test.provided;\n\n@id(\"main\")\nfn main() -> i64\n{{\n{body}\n}}\n");
    let program = parse(&source, Path::new("provided.spx")).unwrap();
    assert!(verify::verify(&program).is_empty(), "{source}");
    let resolved = hir::resolve(&program).unwrap();
    let admitted = resolved
        .functions
        .iter()
        .map(|function| (function.id.as_str(), function))
        .collect();
    let entry = resolved
        .functions
        .iter()
        .find(|function| function.id.as_str() == "main")
        .unwrap();
    TAKEN.with(|taken| taken.set(0));
    let (outcome, steps, _, _) = evaluate_resolved_entry_with_utf8_budget(
        entry,
        &[],
        &admitted,
        &resolved,
        budget,
        false,
        texts,
    );
    let outcome = outcome.map_err(|flow| match flow {
        Flow::Failure(status) => format!("{status:?}"),
        Flow::Exhausted => "exhausted".to_owned(),
        _ => "other".to_owned(),
    });
    (outcome, steps, TAKEN.with(Cell::get))
}

/// The step counts come from the step profile of each source on many arguments,
/// and depend on how the source is lowered. Each function has to agree with its
/// source, or it is silently as slow as before.
#[test]
fn every_operation_agrees_with_its_source() {
    let view = |text: &str| format!("let {text};");
    for (setup, call) in [
        (
            view("a = \"x,y\"") + &view("b = \",\""),
            "let r: Vec<string> = string_split(string_as_str(a), string_as_str(b)); 1",
        ),
        (
            view("a = \"x\\ny\""),
            "let r: Vec<string> = string_lines(string_as_str(a)); 1",
        ),
        (
            view("a = \"x y\""),
            "let r: Vec<string> = string_words(string_as_str(a)); 1",
        ),
        (
            view("a = \"xx\"") + &view("b = \"x\""),
            "string_count(string_as_str(a), string_as_str(b)) - 1",
        ),
        (
            view("a = \"xx\"") + &view("b = \"x\""),
            "let r = string_replace(string_as_str(a), string_as_str(b), string_as_str(a)); 1",
        ),
        (
            view("a: Vec<string> = [\"x\", \"y\"]") + &view("b = \",\""),
            "let r = string_join(a, string_as_str(b)); 1",
        ),
        (
            view("a = \"xy\"") + &view("b = \"y\""),
            "let r = string_ends_with(string_as_str(a), string_as_str(b)); 1",
        ),
        (
            view("a = \"xy\""),
            "let r = string_repeat(string_as_str(a), 3); 1",
        ),
        (
            view("a = \"xy\"") + &view("b = \".\""),
            "let r = string_pad_left(string_as_str(a), 5, string_as_str(b)); 1",
        ),
        (
            view("a = \"xy\"") + &view("b = \".\""),
            "let r = string_pad_right(string_as_str(a), 5, string_as_str(b)); 1",
        ),
        (
            view("a = \"..xy\"") + &view("b = \".\""),
            "let r = string_trim_start(string_as_str(a), string_as_str(b)); 1",
        ),
        (
            view("a = \"xy..\"") + &view("b = \".\""),
            "let r = string_trim_end(string_as_str(a), string_as_str(b)); 1",
        ),
        (
            view("a = \".xy.\"") + &view("b = \".\""),
            "let r = string_trim_chars(string_as_str(a), string_as_str(b)); 1",
        ),
        (
            view("a = \"xy\""),
            "let r: Vec<char> = string_chars(string_as_str(a)); 1",
        ),
        (
            view("a: Vec<string> = [\"x\", \"y\"]") + &view("b = \"y\""),
            "vec_index_of_string(a, string_as_str(b))",
        ),
        (
            view("a: Vec<string> = [\"x\", \"y\"]"),
            "let r: Vec<string> = vec_reverse_string(a); 1",
        ),
        (view("a: Vec<i64> = [3, -2]"), "vec_sum_i64(a)"),
        (
            view("a: Vec<f64> = [0.5, 1.5]"),
            "let r = vec_sum_f64(a); 1",
        ),
        (
            view("a = \"-12.375\""),
            "match string_to_f64(string_as_str(a)) { Some(x) => if x == -12.375 { 1 } else { 0 }, None => 0, }",
        ),
    ] {
        let body = format!("    {setup}\n    {call}");
        let (outcome, _, taken) = run(&body, 100_000);
        assert_eq!((outcome, taken), (Ok(Value::Int(1)), 1), "{call}");
    }
}

/// With one step less than it needs, the source runs and stops at that step.
#[test]
fn the_budget_ends_a_call_where_the_source_ends() {
    let body = "    let a = \"x,y,z\";\n    let b = \",\";\n    let r: Vec<string> = string_split(string_as_str(a), string_as_str(b));\n    i64_from_usize(vec_len<string>(r))";
    let (outcome, steps, taken) = run(body, 100_000);
    assert_eq!((outcome, taken), (Ok(Value::Int(3)), 1));
    assert_eq!(run(body, steps).0, Ok(Value::Int(3)));
    for budget in [steps - 1, steps / 2, 40] {
        let (outcome, used, _) = run(body, budget);
        assert_eq!((outcome, used), (Err("exhausted".to_owned()), budget));
    }
    let (_, _, taken) = run(body, steps / 2);
    assert_eq!(taken, 0);
}

/// A failure is the one of the source, and a function that the file writes
/// itself is never taken for a provided one.
#[test]
fn failures_and_written_functions_run_their_source() {
    let empty = "    let a = \"x\";\n    let b = \"\";\n    string_count(string_as_str(a), string_as_str(b))";
    let (outcome, _, taken) = run(empty, 100_000);
    assert!(outcome.is_err());
    assert_eq!(taken, 0);
    let written = "    string_count(\"xx\", \"x\")\n}\n\n@id(\"own.string_count\")\nfn string_count(text: string, part: string) -> i64\n{\n    7";
    let (outcome, _, taken) = run(written, 100_000);
    assert_eq!((outcome, taken), (Ok(Value::Int(7)), 0));
}

/// The digits and the rounding of a number decide how many steps its source
/// takes, so the operation counts them as it goes.
#[test]
fn a_number_takes_the_steps_of_its_source() {
    for text in [
        "0",
        "-0.0",
        "12",
        "3.25",
        "0.1",
        "-123456789.987654321",
        "0.000000000000000000000000000000000000005",
        "9007199254740993",
        "9007199254740995",
        "9007199254740992.0000000000000000001",
        "9007199254740993.0000000000000000000000000000000000001",
        "4503599627370497.000000000000000001",
        "9223372036854775807.5",
        "9223372036854775808",
        "3.111111111111111111111111111111111111111111111111111111",
        "3.1111111111111111111111111111111111111111111111111111111",
        "",
        "-",
        "--1",
        ".5",
        "1.",
        "1.2.3",
        "item",
        "1\u{e9}",
    ] {
        let body = format!(
            "    let a = \"{text}\";
    match string_to_f64(string_as_str(a)) {{
        Some(x) => {{ let y: f64 = x; string_len(string_format(\"{{}}\", y)) }}
        None => 0 - 1,
    }}"
        );
        let watched = Utf8MaterializationBudget::Bytes(u64::MAX);
        let (expected, steps, taken) = run_within(&body, 100_000, watched);
        assert!(expected.is_ok(), "{text}");
        assert_eq!(taken, 0, "{text}");
        assert_eq!(run(&body, 100_000), (expected, steps, 1), "{text}");
        for budget in [steps - 1, steps / 2, 40] {
            let (outcome, used, _) = run(&body, budget);
            assert_eq!((outcome, used), (Err("exhausted".to_owned()), budget));
        }
        // The value, against the reader of the standard library.
        let number = decimal(text, u64::MAX).unwrap().0;
        if let Some(number) = number {
            assert_eq!(
                number.to_bits(),
                text.parse::<f64>().unwrap().to_bits(),
                "{text}"
            );
        }
    }
}
