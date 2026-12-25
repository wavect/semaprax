//! Every checked operation that a Web module does without a call, at its bound and
//! one past it: the interpreter, native code and the Web package give the same
//! value or the same failure status.
//!
//! The operands arrive as parameters, so no engine knows them where it decides
//! whether an operation needs its check. The rows with a literal divisor and the
//! counted loop are the ones whose check a Web module leaves out.
use crate::backend_tools::command_available;
use crate::temp_dir::TempDir;

enum Expected {
    Value(i64),
    Failure(&'static str, u64),
}
use Expected::{Failure, Value};

const A: &str = "semaprax.arithmetic.v1";
const C: &str = "semaprax.convert.v1";
const V: &str = "semaprax.vec.v1";

/// What the row is, the body of `subject(x, y)`, its arguments, and the outcome.
const ROWS: &[(&str, &str, i64, i64, Expected)] = &[
    (
        "add at the top",
        "x + y",
        9_223_372_036_854_775_806,
        1,
        Value(i64::MAX),
    ),
    (
        "add past the top",
        "x + y",
        i64::MAX,
        1,
        Failure(A, 1),
    ),
    (
        "add at the bottom",
        "x + y",
        -9_223_372_036_854_775_807,
        -1,
        Value(i64::MIN),
    ),
    (
        "add past the bottom",
        "x + y",
        i64::MIN,
        -1,
        Failure(A, 1),
    ),
    (
        "sub at the bottom",
        "x - y",
        -9_223_372_036_854_775_807,
        1,
        Value(i64::MIN),
    ),
    (
        "sub past the bottom",
        "x - y",
        i64::MIN,
        1,
        Failure(A, 2),
    ),
    (
        "sub at the top",
        "x - y",
        -1,
        i64::MIN,
        Value(i64::MAX),
    ),
    (
        "sub past the top",
        "x - y",
        0,
        i64::MIN,
        Failure(A, 2),
    ),
    (
        "mul at the top",
        "x * y",
        4_611_686_018_427_387_903,
        2,
        Value(9_223_372_036_854_775_806),
    ),
    (
        "mul past the top",
        "x * y",
        4_611_686_018_427_387_904,
        2,
        Failure(A, 3),
    ),
    (
        "mul at the bottom",
        "x * y",
        -4_611_686_018_427_387_904,
        2,
        Value(i64::MIN),
    ),
    (
        "mul past the bottom",
        "x * y",
        -4_611_686_018_427_387_905,
        2,
        Failure(A, 3),
    ),
    (
        "mul of the least by -1",
        "x * y",
        i64::MIN,
        -1,
        Failure(A, 3),
    ),
    (
        "square at the top",
        "x * y",
        3_037_000_499,
        3_037_000_499,
        Value(9_223_372_030_926_249_001),
    ),
    (
        "square past the top",
        "x * y",
        3_037_000_500,
        3_037_000_500,
        Failure(A, 3),
    ),
    (
        "div truncates",
        "x / y",
        -7,
        2,
        Value(-3),
    ),
    (
        "div of the least",
        "x / y",
        i64::MIN,
        1,
        Value(i64::MIN),
    ),
    (
        "div by zero",
        "x / y",
        7,
        0,
        Failure(A, 4),
    ),
    (
        "div of the least by -1",
        "x / y",
        i64::MIN,
        -1,
        Failure(A, 5),
    ),
    (
        "div by a positive literal",
        "x / 7 + y",
        i64::MIN,
        0,
        Value(-1_317_624_576_693_539_401),
    ),
    (
        "rem keeps the sign",
        "x % y",
        -7,
        2,
        Value(-1),
    ),
    (
        "rem by zero",
        "x % y",
        7,
        0,
        Failure(A, 6),
    ),
    (
        "rem of the least by -1",
        "x % y",
        i64::MIN,
        -1,
        Failure(A, 7),
    ),
    (
        "rem by a positive literal",
        "x % 7 + y",
        i64::MIN,
        0,
        Value(-1),
    ),
    (
        "neg at the top",
        "0 - y + -x",
        -9_223_372_036_854_775_807,
        0,
        Value(i64::MAX),
    ),
    (
        "neg of the least",
        "0 - y + -x",
        i64::MIN,
        0,
        Failure(A, 8),
    ),
    (
        "a counter that fits",
        "{ let mut t = 0; for i in 0..x { t = t + (i * y + y) % 7; } t }",
        1000,
        3,
        Value(3003),
    ),
    (
        "a counter times a large number",
        "{ let mut t = 0; for i in 0..x { t = t + i * y; } t }",
        3,
        i64::MAX,
        Failure(A, 3),
    ),
    (
        "shift left to the sign",
        "i64_shl(x, y)",
        1,
        63,
        Value(i64::MIN),
    ),
    (
        "shift left by 64",
        "i64_shl(x, y)",
        1,
        64,
        Failure(C, 1),
    ),
    (
        "shift by a negative count",
        "i64_shr(x, y)",
        1,
        -1,
        Failure(C, 1),
    ),
    (
        "shift right keeps the sign",
        "i64_shr(x, y)",
        i64::MIN,
        63,
        Value(-1),
    ),
    (
        "logical shift right",
        "i64_ushr(x, y)",
        i64::MIN,
        63,
        Value(1),
    ),
    (
        "usize from zero",
        "i64_from_usize(usize_from_i64(x)) + y",
        0,
        0,
        Value(0),
    ),
    (
        "usize from a negative",
        "i64_from_usize(usize_from_i64(x)) + y",
        -1,
        0,
        Failure(C, 1),
    ),
    (
        "usize below zero",
        "i64_from_usize(usize_from_i64(x) - usize_from_i64(y))",
        1,
        2,
        Failure(A, 2),
    ),
    (
        "usize product past the top",
        "i64_from_usize(usize_from_i64(x) * usize_from_i64(y))",
        4_294_967_296,
        4_294_967_296,
        Failure(A, 3),
    ),
    (
        "u8 at the top",
        "i64_from_u8(u8_from_i64(x)) + y",
        255,
        0,
        Value(255),
    ),
    (
        "u8 past the top",
        "i64_from_u8(u8_from_i64(x)) + y",
        256,
        0,
        Failure(C, 1),
    ),
    (
        "u8 from a negative",
        "i64_from_u8(u8_from_i64(x)) + y",
        -1,
        0,
        Failure(C, 1),
    ),
    (
        "char at the top",
        "i64_from_char(char_from_i64(x)) + y",
        1_114_111,
        0,
        Value(1_114_111),
    ),
    (
        "char past the top",
        "i64_from_char(char_from_i64(x)) + y",
        1_114_112,
        0,
        Failure(C, 1),
    ),
    (
        "char in the surrogates",
        "i64_from_char(char_from_i64(x)) + y",
        55296,
        0,
        Failure(C, 1),
    ),
    (
        "last element",
        "{ let v = vec_of<i64>(1, 2, 3); vec_get<i64>(v, usize_from_i64(x)) + y }",
        2,
        0,
        Value(3),
    ),
    (
        "element past the end",
        "{ let v = vec_of<i64>(1, 2, 3); vec_get<i64>(v, usize_from_i64(x)) + y }",
        3,
        0,
        Failure(V, 2),
    ),
    (
        "last element by index",
        "{ let v = vec_of<i64>(1, 2, 3); v[usize_from_i64(x)] + y }",
        2,
        0,
        Value(3),
    ),
    (
        "index past the end",
        "{ let v = vec_of<i64>(1, 2, 3); v[usize_from_i64(x)] + y }",
        3,
        0,
        Failure(V, 2),
    ),
    (
        "a loop over all elements",
        "{ let v = vec_of<i64>(1, 2, 3); let mut t = y; let mut i = 0usize; while i < usize_from_i64(x) { t = t + vec_get<i64>(v, i); i = i + 1usize; } t }",
        3,
        0,
        Value(6),
    ),
    (
        "a loop one past the elements",
        "{ let v = vec_of<i64>(1, 2, 3); let mut t = y; let mut i = 0usize; while i < usize_from_i64(x) { t = t + vec_get<i64>(v, i); i = i + 1usize; } t }",
        4,
        0,
        Failure(V, 2),
    ),
    (
        "last byte",
        "{ let b = bytes_zeroed(3usize); let s = bytes_as_slice(b); match byte_get(s, usize_from_i64(x)) { Some(v) => i64_from_u8(v) + y, None => 0 - 1, } }",
        2,
        5,
        Value(5),
    ),
    (
        "byte past the end",
        "{ let b = bytes_zeroed(3usize); let s = bytes_as_slice(b); match byte_get(s, usize_from_i64(x)) { Some(v) => i64_from_u8(v) + y, None => 0 - 1, } }",
        3,
        5,
        Value(-1),
    ),
];

fn source(body: &str, x: i64, y: i64) -> String {
    format!(
        "module test.bounds;\n\n@id(\"b.subject\")\nfn subject(x: i64, y: i64) -> i64\n{{\n    {body}\n}}\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n    subject({x}, {y})\n}}\n"
    )
}

/// The value, or `domain/code`, of three calls of the Web package.
fn web(source: &str) -> String {
    let program = semaprax::check(source, "bounds.spx").unwrap();
    let root = TempDir::new("checked-bounds-web");
    let package = root.join("web");
    semaprax::wasm::build_web(&program, &package).unwrap();
    std::fs::write(
        package.join("probe.mjs"),
        "import {readFile} from 'node:fs/promises';
import {instantiateBytes, semanticStatus} from './semaprax.js';
const {instance} = await instantiateBytes(await readFile('./app.wasm'));
let first;
for (let round = 0; round < 3; round++) {
  let shown;
  try { shown = String(instance.exports.semaprax_main()); }
  catch (error) {
    const status = semanticStatus(error);
    if (status === null) throw error;
    shown = `${status.domain_id}/${status.code}`;
  }
  first ??= shown;
  if (shown !== first) throw new Error(`call ${round}: ${shown} after ${first}`);
}
process.stdout.write(first);
",
    )
    .unwrap();
    let output = std::process::Command::new("node")
        .arg("probe.mjs")
        .current_dir(&package)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{source}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn checked_operations_agree_at_their_bounds_on_every_engine() {
    for (label, body, x, y, expected) in ROWS {
        let source = source(body, *x, *y);
        let interpreted = crate::probes::run_cli(&source, "bounds", false);
        let shown = String::from_utf8_lossy(&interpreted.stdout);
        let errors = String::from_utf8_lossy(&interpreted.stderr);
        // The words in brackets after the status, which native code repeats.
        let mut meaning = None;
        match expected {
            Value(value) => {
                assert!(interpreted.status.success(), "{label}: {errors}");
                assert_eq!(shown.trim(), value.to_string(), "{label}");
            }
            Failure(domain, code) => {
                assert!(!interpreted.status.success(), "{label}: {shown}");
                let status = format!("{domain}/{code}");
                let at = errors
                    .find(&status)
                    .unwrap_or_else(|| panic!("{label}: {errors}"));
                let rest = &errors[at + status.len()..];
                meaning = rest
                    .strip_prefix(" (")
                    .and_then(|rest| rest.split_once(')'))
                    .map(|(words, _)| words.to_owned());
            }
        }
        if command_available("clang") {
            let (success, stdout, stderr) = crate::probes::native_cli(&source, "bounds");
            match expected {
                Value(value) => {
                    assert!(success, "{label}: {stderr}");
                    assert_eq!(stdout, value.to_string(), "{label}");
                }
                Failure(..) => {
                    assert!(!success, "{label}: {stdout}");
                    if let Some(meaning) = &meaning {
                        assert!(stderr.contains(meaning.as_str()), "{label}: {stderr}");
                    }
                }
            }
        }
        if command_available("node") {
            let wanted = match expected {
                Value(value) => value.to_string(),
                Failure(domain, code) => format!("{domain}/{code}"),
            };
            assert_eq!(web(&source), wanted, "{label}");
        }
    }
}
