//! Programs that only print: one profile on the interpreter and native C11.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{parse, verify};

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

fn main_with(permits: &str, declarations: &str, body: &str) -> String {
    format!("module test.p;\npermit {{ {permits} }}\n{declarations}@id(\"main\")\nfn main() -> i64\n    uses {{ {permits} }}\n{{\n{body}\n}}\n")
}

fn printing(body: &str) -> String {
    main_with("process.stdout.write", "", body)
}

fn errors(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    verify::verify(&parse(source, Path::new("printing.spx")).unwrap())
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect()
}

const RECORDS: &str = r#"@id("p.point")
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
