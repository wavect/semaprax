//! `run` and `run --native` say where an operation failed: the expression as
//! the author wrote it, its function, its operands and its position.

use super::{cli, write_temp};

const HEAD: &str = "module fault;\n";

/// One faulting program and the lines that locate its failure.
struct Case {
    source: &'static str,
    meaning: &'static str,
    /// Its first occurrence in the source is the failing one.
    expression: &'static str,
    function: &'static str,
    operands: &'static str,
}

const CASES: &[Case] = &[
    // A called function.
    Case {
        source: "@id(\"fault.at\") fn at(v: borrow Vec<i64>, i: usize) -> i64 { v[i] }\n@id(\"app.main\") fn main() -> i64 { let v = [1, 2, 3]; 1 + at(v, 7usize) }\n",
        meaning: "vector index out of bounds",
        expression: "v[i]",
        function: "fault.at",
        operands: "index 7, length 3",
    },
    // A loop and a compound assignment, in a function without an `@id`.
    Case {
        source: "fn sum(n: i64) -> i64\n{\n    let mut total = 9223372036854775806;\n    for i in 0..n {\n        total += i;\n    }\n    total\n}\nfn main() -> i64 { sum(5) }\n",
        meaning: "addition overflow",
        expression: "total += i",
        function: "auto:fault.sum",
        operands: "9223372036854775807 + 2",
    },
    // A generic instance: the position is the one in the template.
    Case {
        source: "@id(\"fault.first\") fn first<T>(value: T, by: i64) -> i64 { 7 / (by - 4) }\n@id(\"app.main\") fn main() -> i64 { first<bool>(true, 4) }\n",
        meaning: "division by zero",
        expression: "7 / (by - 4)",
        function: "fault.first",
        operands: "7 / 0",
    },
    // A closure body belongs to the function it is written in.
    Case {
        source: "@id(\"app.main\") fn main() -> i64 {\n    let k = 9223372036854775807;\n    let f = fn(x: i64) -> i64 { x * k };\n    f(3)\n}\n",
        meaning: "multiplication overflow",
        expression: "x * k",
        function: "app.main",
        operands: "3 * 9223372036854775807",
    },
    Case {
        source: "@id(\"app.main\") fn main() -> i64 { let mut v = [1, 2]; let i = 2usize; v[i] = 9; v[0] }\n",
        meaning: "vector index out of bounds",
        expression: "v[i] = 9",
        function: "app.main",
        operands: "index 2, length 2",
    },
    Case {
        source: "@id(\"app.main\") fn main() -> i64 { let n = 0 - 3; i64_from_usize(usize_from_i64(n)) }\n",
        meaning: "conversion out of range",
        expression: "usize_from_i64(n)",
        function: "app.main",
        operands: "-3",
    },
    // Text is reported by its length, never by its content.
    Case {
        source: "@id(\"app.main\") fn main() -> i64 { let text = \"secret\"; string_byte_at(text, 9) }\n",
        meaning: "text offset or index out of range",
        expression: "string_byte_at(text, 9)",
        function: "app.main",
        operands: "<string 6 bytes>, 9",
    },
    Case {
        source: "@id(\"fault.part\") fn part(bytes: borrow Slice<u8>, end: usize) -> i64\n{\n    let some = byte_range(bytes, 1usize, end);\n    i64_from_usize(byte_len(some))\n}\n@id(\"app.main\") fn main() -> i64 { let a = [1u8, 2u8, 3u8]; let s = array_as_slice(a); part(s, 9usize) }\n",
        meaning: "",
        expression: "byte_range(bytes, 1usize, end)",
        function: "fault.part",
        operands: "start 1, end 9, length 3",
    },
    Case {
        source: "@id(\"app.main\") fn main() -> i64 {\n    let at = 4usize;\n    let next = bytes_set(bytes_zeroed(4usize), at, 1u8);\n    let view = bytes_as_slice(next);\n    i64_from_usize(byte_len(view))\n}\n",
        meaning: "",
        expression: "bytes_set(bytes_zeroed(4usize), at, 1u8)",
        function: "app.main",
        operands: "index 4, length 4",
    },
];

fn located(case: &Case, path: &str, source: &str) -> String {
    let offset = source.find(case.expression).expect("expression in source");
    let line = source[..offset].matches('\n').count() + 1;
    let column = offset - source[..offset].rfind('\n').map_or(0, |at| at + 1) + 1;
    format!(
        "  fault: {} in {}\n  operands: {}\n  source: {path}:{line}:{column}\n",
        case.expression, case.function, case.operands
    )
}

#[test]
fn run_locates_the_failing_expression_and_shows_its_operands() {
    for case in CASES {
        let source = format!("{HEAD}{}", case.source);
        let path = write_temp(&source);
        let shown = path.to_str().unwrap();
        let (code, output, error) = cli(&["run", shown]);
        assert_eq!((code, output.as_str()), (1, ""), "{error}");
        let (status, detail) = error.split_once('\n').unwrap();
        assert!(
            status.starts_with("single-file execution failed with language status "),
            "{error}"
        );
        if !case.meaning.is_empty() {
            assert!(status.ends_with(&format!(" ({})", case.meaning)), "{error}");
        }
        assert_eq!(detail, located(case, shown, &source));
        assert!(!error.contains("secret"), "{error}");
    }
}

#[test]
fn run_adds_no_location_to_json_or_to_a_program_that_does_not_fail() {
    let source = format!("{HEAD}{}", CASES[0].source);
    let path = write_temp(&source);
    let (code, output, error) = cli(&["run", path.to_str().unwrap(), "--json"]);
    assert_eq!((code, error.as_str()), (1, ""));
    let envelope: serde_json::Value = serde_json::from_str(&output).unwrap();
    let outcome = envelope["payload"]["outcome"].as_object().unwrap();
    assert_eq!(outcome.keys().collect::<Vec<_>>(), ["kind", "status"]);

    let path = write_temp(&source.replace("7usize", "2usize"));
    let run = cli(&["run", path.to_str().unwrap()]);
    assert_eq!(run, (0, "4\n".to_owned(), String::new()));

    // A false clause stays a contract failure, also below a failed operation.
    let path = write_temp(
        "module fault;\n@id(\"fault.need\") fn need(n: i64) -> i64 requires n > 0 { n }\n@id(\"app.main\") fn main() -> i64 { 1 + need(0) }\n",
    );
    let (_, _, error) = cli(&["run", path.to_str().unwrap()]);
    assert!(
        error.contains("  contract: requires n > 0 in fault.need\n") && !error.contains("fault: "),
        "{error}"
    );
}

/// Native code keeps only the kind of a failure; an effect-free program is
/// replayed in the interpreter for the rest, and the report says so. The
/// status of `run --native` is 1, as on the interpreter (#3001).
#[test]
fn native_run_locates_by_replay_only_without_effects() {
    for (index, code, kind) in [
        (
            0,
            1,
            "error: vector index out of bounds\nSEMAPRAX operation failure: semaprax.vec.v1/2\n",
        ),
        (
            1,
            1,
            "SEMAPRAX checked arithmetic failure: addition overflow\n",
        ),
    ] {
        let case = &CASES[index];
        let source = format!("{HEAD}{}", case.source);
        let path = write_temp(&source);
        let shown = path.to_str().unwrap();
        let (exit, output, error) = cli(&["run", shown, "--native"]);
        assert_eq!((exit, output.as_str()), (code, ""), "{error}");
        assert_eq!(
            error.replace("\r\n", "\n"),
            format!(
                "{kind}  located by replaying the program in the interpreter ({}):\n{}",
                case.meaning,
                located(case, shown, &source)
            )
        );
    }

    let path = write_temp(
        "module fault;\npermit { process.stdout.write }\n@id(\"app.main\") fn main() -> i64 { let zero = 0; 7 / zero }\n",
    );
    let (exit, output, error) = cli(&["run", path.to_str().unwrap(), "--native"]);
    // A printing program is a command. It is not run again: it says itself how
    // to find the place, and `run` does find it.
    let help = "  help: `semaprax run <file>` with the same arguments and input reports where it failed; that performs the effects of the program again\n";
    assert_eq!((exit, output.as_str()), (1, ""), "{error}");
    assert_eq!(
        error.replace("\r\n", "\n"),
        format!("SEMAPRAX checked arithmetic failure: invalid division\n{help}")
    );
    let (exit, _, error) = cli(&["run", path.to_str().unwrap()]);
    assert_eq!(exit, 1, "{error}");
    assert!(error.contains("  fault: 7 / zero in app.main\n"), "{error}");

    // A clause, and the value 1 of `main`, which is no failure.
    for (body, clause) in [
        ("need(0)", "  contract: requires n > 0 in fault.need\n"),
        ("1", ""),
    ] {
        let path = write_temp(&format!(
            "module fault;\npermit {{ process.stdout.write }}\n@id(\"fault.need\") fn need(n: i64) -> i64 requires n > 0 {{ n }}\n@id(\"app.main\") fn main() -> i64 {{ {body} }}\n"
        ));
        let (exit, output, error) = cli(&["run", path.to_str().unwrap(), "--native"]);
        let error = error.replace("\r\n", "\n");
        assert_eq!((exit, output.as_str()), (1, ""), "{error}");
        assert_eq!(error.contains(help), !clause.is_empty(), "{error}");
        assert!(error.contains(clause), "{error}");
    }

    // A replay has the interpreter's bounds: the native run already ended.
    for (body, note) in [
        (
            "let mut left = 9; for i in 0..400000 { left = i - 399999; } 7 / left",
            "  help: a replay of 1000000 steps did not reach the failure; `semaprax run <file> --max-steps N` reports the expression\n",
        ),
        (
            "let packet = Packet { name: bytes_zeroed(2usize), count: 1 }; let moved = packet with { count: 0 }; 7 / moved.count",
            "  the interpreter cannot replay this program, so its place is unknown\n",
        ),
    ] {
        let path = write_temp(&format!(
            "{HEAD}@id(\"fault.packet\") record Packet {{ @id(\"fault.packet.name\") name: Bytes, @id(\"fault.packet.count\") count: i64 }}\n@id(\"app.main\") fn main() -> i64 {{ {body} }}\n"
        ));
        let (exit, output, error) = cli(&["run", path.to_str().unwrap(), "--native"]);
        assert_eq!((exit, output.as_str()), (1, ""), "{error}");
        assert_eq!(
            error.replace("\r\n", "\n"),
            format!("SEMAPRAX checked arithmetic failure: invalid division\n{note}")
        );
    }
}
