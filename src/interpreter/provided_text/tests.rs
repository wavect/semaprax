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
            view("a: f64 = 0.1"),
            "let r = f64_shortest_text(a); string_len(r) - 2",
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

const TEXTS: [&str; 41] = [
    "0",
    "-0.0",
    "12",
    "3.25",
    "0.1",
    "1e+16",
    "1E-5",
    "2.5e3",
    "-7e-05",
    "5e-324",
    "2.4703282292062327e-324",
    "2.4703282292062328e-324",
    "2.225073858507201e-308",
    "1.7976931348623157e308",
    "1.7976931348623159e308",
    "1e400",
    "-1e-400",
    "0e99999999999",
    "-123456789.987654321",
    "0.000000000000000000000000000000000000005",
    "9007199254740993",
    "9007199254740995",
    "9007199254740992.0000000000000000001",
    "9007199254740993.0000000000000000000000000000000000001",
    "900719925474099300000000000000000000000000000000e-32",
    "9223372036854775808",
    "3.1111111111111111111111111111111111111111111111111111111111111",
    "",
    "-",
    "--1",
    "+1",
    ".5",
    "1.",
    "1.2.3",
    "1e",
    "1e+",
    "1e5.0",
    "inf",
    "NaN",
    "0x10",
    "1\u{e9}",
];

/// A call takes the same steps whatever its value is, also where a counted text
/// budget keeps it on its source, and both give the same value.
#[test]
fn a_number_and_a_text_have_a_fixed_charge() {
    let watched = Utf8MaterializationBudget::Bytes(u64::MAX);
    let other = |value: &str| {
        format!("    let a = \"1\";\n    match string_to_f64(string_as_str(a)) {{ Some(x) => {{ let y: f64 = x; {value} }} None => 0 - 1, }}")
    };
    let (_, base, _) = run(&other("0"), 100_000);
    for text in TEXTS {
        let body = other("0").replacen('1', text, 1);
        let (outcome, steps, taken) = run(&body, 100_000);
        let read = numbers::number(text);
        let expected = Ok(Value::Int(if read.is_some() { 0 } else { -1 }));
        assert_eq!((&outcome, taken), (&expected, 1), "{text}");
        let (source, source_steps, taken) = run_within(&body, 100_000, watched.clone());
        assert_eq!((source, source_steps, taken), (outcome, steps, 0), "{text}");
        if read.is_some() {
            assert_eq!(steps, base - 1 + text.len(), "{text}");
        }
        for budget in [steps - 1, steps / 2, 40] {
            let (outcome, used, _) = run(&body, budget);
            assert_eq!((outcome, used), (Err("exhausted".to_owned()), budget));
        }
    }
    let value = |text: &str| {
        format!("    let y: f64 = {text};\n    let t = f64_shortest_text(y);\n    string_len(t)")
    };
    let (_, base, taken) = run(&value("0.5"), 100_000);
    assert_eq!(taken, 1);
    for text in ["0.0", "123456789.0", "1.2345678901234567", "1.0e300"] {
        let (outcome, steps, taken) = run(&value(text), 100_000);
        assert_eq!((steps, taken), (base, 1), "{text}");
        let source = run_within(&value(text), 100_000, watched.clone());
        assert_eq!(source, (outcome, steps, 0), "{text}");
    }
}

/// The value itself, bit by bit, against the sources that every other engine
/// runs. `scripts/check_f64_text.py` compares both with Python on more values.
#[test]
fn a_number_and_a_text_are_those_of_their_sources() {
    let mut texts = TEXTS.map(str::to_owned).to_vec();
    texts.extend(["1125899906842624.2", "2.9802322387695312e-08"].map(str::to_owned));
    let mut bits = 0x9e37_79b9_7f4a_7c15u64;
    for _ in 0..60 {
        bits ^= bits << 13;
        bits ^= bits >> 7;
        bits ^= bits << 17;
        let value = f64::from_bits(bits);
        if value.is_finite() {
            let text = numbers::shortest_text(value);
            assert_eq!(numbers::number(&text).map(f64::to_bits), Some(bits));
            texts.push(text);
        }
    }
    let watched = Utf8MaterializationBudget::Bytes(u64::MAX);
    for text in texts {
        let written = numbers::number(&text).map_or("none".to_owned(), numbers::shortest_text);
        let body = format!(
            "    let a = \"{text}\";\n    let want = \"{written}\";\n    \
             let got = match string_to_f64(string_as_str(a)) {{ Some(x) => f64_shortest_text(x), None => \"none\", }};\n    \
             if got == want {{ 1 }} else {{ 0 }}"
        );
        for texts in [Utf8MaterializationBudget::UnlimitedLegacy, watched.clone()] {
            let (outcome, _, _) = run_within(&body, 100_000, texts);
            assert_eq!(outcome, Ok(Value::Int(1)), "{text} {written}");
        }
    }
}
