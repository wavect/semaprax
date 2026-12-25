use super::*;
use std::cell::Cell;

thread_local! {
    /// Calls that the operation answered.
    pub(super) static TAKEN: Cell<usize> = const { Cell::new(0) };
}

/// The outcome, the steps, and how many calls took the operation.
fn run(body: &str, budget: usize) -> (Result<Value, String>, usize, usize) {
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
        Utf8MaterializationBudget::UnlimitedLegacy,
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
