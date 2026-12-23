//! Programs that only print: one profile on the interpreter and native C11,
//! repeated writes in program order, and one output budget per run.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

fn engines() -> Vec<bool> {
    if command_available("clang") {
        vec![false, true]
    } else {
        vec![false]
    }
}

fn run(source: &str, native: bool) -> (Option<i32>, String, String) {
    let output = crate::probes::run_cli(source, "printing", native);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The same result and output on every engine, with nothing on stderr.
fn prints(source: &str, code: i32, stdout: &str) {
    for native in engines() {
        let (actual, out, stderr) = run(source, native);
        assert_eq!(
            (actual, out.as_str(), stderr.as_str()),
            (Some(code), stdout, ""),
            "native={native}\n{source}"
        );
    }
}

/// The same checked failure on every engine, with no output published.
fn fails(source: &str, interpreter: &str, native_text: &str) {
    for native in engines() {
        let (code, stdout, stderr) = run(source, native);
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "{native}: {stderr}");
        let text = if native { native_text } else { interpreter };
        assert!(stderr.contains(text), "native={native}: {stderr}");
    }
}

pub(super) fn main_with(permits: &str, declarations: &str, body: &str) -> String {
    format!("module test.p;\npermit {{ {permits} }}\n{declarations}@id(\"main\")\nfn main() -> i64\n    uses {{ {permits} }}\n{{\n{body}\n}}\n")
}

pub(super) fn printing(body: &str) -> String {
    main_with("process.stdout.write", "", body)
}

fn errors(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    verify::verify(&parse(source, Path::new("printing.spx")).unwrap())
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect()
}

/// `fmt` prints the writes a program means, with an equal graph.
fn round_trips(source: &str) -> String {
    let short = parse(source, Path::new("printing.spx")).unwrap();
    let canonical = format::canonical(&short);
    let explicit = parse(&canonical, Path::new("printing.spx")).unwrap();
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&short).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    canonical
}

pub(super) const RECORDS: &str = r#"@id("p.point")
record Point {
    @id("p.point.x")
    x: i64,
    @id("p.point.y")
    y: i64,
}

@id("p.line")
fn line(name: string, view: borrow str, point: Point) -> string
{
    name + string_from_str(view) + string_from_i64(point.x + point.y)
}

"#;

/// A file that permits only stdout keeps its behavior: the output, then
/// `main`'s value on its own line, and status 0 for every value.
#[test]
fn a_program_that_only_prints_runs_on_both_engines() {
    prints(&printing("    println(\"hi\");\n    0"), 0, "hi\n0\n");
    prints(&printing("    println(\"hi\");\n    -300"), 0, "hi\n-300\n");
    prints(&printing("    7"), 0, "7\n");
    prints(
        &main_with(
            "process.stdout.write",
            RECORDS,
            "    let view = \"=\";\n    println(line(\"sum\", string_as_str(view), Point { x: 1, y: 2 }));\n    0",
        ),
        0,
        "sum=3\n0\n",
    );
    fails(
        &printing("    println(\"hi\");\n    let zero = 0;\n    1 / zero"),
        "semaprax.arithmetic.v1",
        "checked arithmetic failure",
    );
}

/// The shared profile adds no authority to a program that only prints.
#[test]
fn a_program_that_only_prints_gains_no_authority() {
    let arguments = printing("    let count = args_len();\n    println(\"hi\");\n    0");
    assert_eq!(errors(&arguments)[0].code, "SPX-E102");
    let stdin = main_with(
        "process.stdin.read, process.stdout.write",
        "",
        "    println(\"hi\");\n    0",
    );
    for native in engines() {
        let (code, stdout, stderr) = run(&stdin, native);
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "{native}: {stderr}");
    }
}

pub(super) const REPEATED: &str = r#"module test.p;
permit { process.stdout.write }

@id("p.show")
fn show(label: string, value: i64) -> i64
    uses { process.stdout.write }
{
    println(label + "=" + string_from_i64(value));
    if value > 1 {
        println("large");
    }
    value
}

@id("main")
fn main() -> i64
    uses { process.stdout.write }
{
    println("start");
    let mut total = 0;
    for i in 0..3 {
        println(string_from_i64(i));
        if i == 1 {
            let mark = "one";
            let bytes = string_as_str(mark);
            let written = stdout_write(str_as_bytes(bytes));
        }
        total += i;
    }
    let shown = show("a", 1) + show("b", 2);
    println("total " + string_from_i64(total + shown));
    0
}
"#;

#[test]
fn repeated_writes_print_in_program_order() {
    let expected = "start\n0\n1\none2\na=1\nb=2\nlarge\ntotal 6\n";
    prints(REPEATED, 0, &format!("{expected}0\n"));
    let command = REPEATED.replace(
        "permit { process.stdout.write }",
        "permit { process.args.read, process.stdout.write }",
    );
    prints(&command, 0, expected);

    let canonical = round_trips(REPEATED);
    assert!(!canonical.contains("stdout_write("), "{canonical}");
    assert_eq!(canonical.matches("stdout_append(").count(), 6);
    // A new `println` in formatted text joins the appends beside it.
    let end = canonical.rfind("    0\n}").unwrap();
    let extended = format!("{}    println(\"end\");\n    0\n}}\n", &canonical[..end]);
    prints(&extended, 0, &format!("{expected}end\n0\n"));
}

/// One write per path keeps the write that cannot fail.
#[test]
fn single_writes_are_unchanged() {
    let source = printing(
        "    let n = 1;\n    if n == 1 { println(\"a\"); } else { println(\"b\"); }\n    0",
    );
    assert!(errors(&source).is_empty(), "{:?}", errors(&source));
    let canonical = round_trips(&source);
    assert_eq!(canonical.matches("stdout_write(").count(), 2);
    assert!(!canonical.contains("stdout_append("), "{canonical}");
    prints(&source, 0, "a\n0\n");
}

/// Stdout and stderr share the budget, and stderr repeats as stdout does.
#[test]
fn repeated_error_output_is_admitted() {
    let source = main_with(
        "process.stderr.write, process.stdout.write",
        "",
        "    let note = \"e\";\n    let bytes = str_as_bytes(string_as_str(note));\n    for i in 0..2 {\n        let count = stderr_write(bytes);\n        println(string_from_i64(i));\n    }\n    0",
    );
    round_trips(&source);
    for native in engines() {
        let (code, stdout, stderr) = run(&source, native);
        assert_eq!(
            (code, stdout.as_str(), stderr.as_str()),
            (Some(0), "0\n1\n", "ee"),
            "native={native}"
        );
    }
}

const OVER_BUDGET: &str = "semaprax.command-output.v1";

/// A run publishes everything or nothing: a later failure discards earlier
/// lines, and so does the write that exceeds the budget.
#[test]
fn a_failed_run_publishes_no_line() {
    fails(
        &printing("    println(\"first\");\n    let zero = 0;\n    let bad = 1 / zero;\n    println(\"second\");\n    0"),
        "semaprax.arithmetic.v1",
        "checked arithmetic failure",
    );
    let lines = |count: usize| {
        printing(&format!(
            "    let line = \"{}\";\n    for i in 0..{count} {{\n        println(line);\n    }}\n    0",
            "x".repeat(1023)
        ))
    };
    let full = format!("{}\n", "x".repeat(1023)).repeat(64);
    assert_eq!(full.len(), 65_536);
    prints(&lines(64), 0, &format!("{full}0\n"));
    fails(&lines(65), OVER_BUDGET, OVER_BUDGET);
}

/// Writers called from a loop, call cycles and mixed explicit operations stay
/// refused, and the help names a form that compiles.
#[test]
fn unsupported_repetition_stays_refused_with_a_way_out() {
    let writer = "@id(\"p.say\")\nfn say(text: string) -> i64\n    uses { process.stdout.write }\n{\n    println(text);\n    0\n}\n";
    let helper = main_with(
        "process.stdout.write",
        writer,
        "    for i in 0..3 {\n        let said = say(\"x\");\n    }\n    0",
    );
    let found = errors(&helper);
    assert!(
        found.iter().any(|item| item.code == "SPX-T252"),
        "{found:?}"
    );

    let cycle = main_with(
        "process.stdout.write",
        "@id(\"p.down\")\nfn down(n: i64) -> i64\n    uses { process.stdout.write }\n{\n    println(string_from_i64(n));\n    println(\"-\");\n    if n == 0 { 0 } else { down(n - 1) }\n}\n",
        "    down(3)",
    );
    assert_eq!(errors(&cycle)[0].code, "SPX-T269");

    let mixed = printing("    let text = \"x\";\n    let bytes = str_as_bytes(string_as_str(text));\n    let a = stdout_write(bytes);\n    let b = stdout_append(bytes);\n    0");
    let found = errors(&mixed);
    assert_eq!(found[0].code, "SPX-T269");
    let help = found[0].help.as_deref().unwrap();
    assert!(help.contains("`stdout_append`"), "{help}");
}
