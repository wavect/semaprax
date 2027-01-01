//! Signed decimals at an explicit scale and rounding policy. Expected texts come
//! from `i128` fractions or from algebraic identities, never from the package's
//! own digit loops.
use super::super::{
    compile_c, interpreter_i64, run_and_capture_i64, temporary, wasm_host::wasm_conformance_js,
};
use semaprax::{codegen, format, project, wasm};
use std::process::Command;

const COMPILER_STACK_BYTES: usize = 16 * 1024 * 1024;
/// Each operation counts two Bytes allocations and one path admits 32.
const CASES_PER_PROGRAM: usize = 14;

struct Case {
    label: String,
    body: String,
}

fn operands(left: &str, right: &str) -> String {
    format!(
        "let left_text = str\"{left}\"; let left = str_as_bytes(left_text); let right_text = str\"{right}\"; let right = str_as_bytes(right_text);"
    )
}

/// `parse` ignores the second operand.
fn expecting(
    op: &str,
    left: &str,
    right: &str,
    scale: i64,
    rounding: u32,
    expected: Result<String, usize>,
) -> Case {
    let (text, code) = match &expected {
        Ok(text) => (text.as_str(), 0),
        Err(code) => ("", *code),
    };
    let call = if op == "parse" {
        format!("parse(left, {scale}, {rounding})")
    } else {
        format!("{op}(left, right, {scale}, {rounding})")
    };
    Case {
        label: format!("{op} {left} {right} scale {scale} rounding {rounding} -> {expected:?}"),
        body: format!(
            "{} let expected_text = str\"{text}\"; let expected = str_as_bytes(expected_text); let value = {call}; verdict(value, expected, {code}usize)",
            operands(left, right)
        ),
    }
}

fn observing(condition: &str, left: &str, right: &str) -> Case {
    Case {
        label: format!("{condition} for `{left}` and `{right}`"),
        body: format!(
            "{} if {condition} {{ 0 }} else {{ 1 }}",
            operands(left, right)
        ),
    }
}

fn ten(power: usize) -> i128 {
    10_i128.pow(u32::try_from(power).unwrap())
}

fn times(left: i128, right: i128) -> i128 {
    left.checked_mul(right)
        .expect("the reference case fits i128")
}

fn units(text: &str) -> (i128, i128) {
    let fraction = text.split_once('.').map_or(0, |(_, digits)| digits.len());
    (text.replace('.', "").parse().unwrap(), ten(fraction))
}

/// The exact result as one fraction, rounded once.
fn reference(
    op: &str,
    left: &str,
    right: &str,
    scale: u32,
    rounding: u32,
) -> Result<String, usize> {
    let ((a, a_unit), (b, b_unit)) = (units(left), units(right));
    let unit = times(a_unit, b_unit);
    let (numerator, denominator) = match op {
        "parse" => (a, a_unit),
        "add" => (times(a, b_unit) + times(b, a_unit), unit),
        "subtract" => (times(a, b_unit) - times(b, a_unit), unit),
        "multiply" => (times(a, b), unit),
        "divide" => (times(a, b_unit), times(b, a_unit)),
        _ => unreachable!("{op}"),
    };
    let negative = (numerator < 0) != (denominator < 0);
    let scale = usize::try_from(scale).unwrap();
    let (numerator, denominator) = (numerator.abs(), denominator.abs());
    let scaled = times(numerator, ten(scale));
    let (quotient, remainder) = (scaled / denominator, scaled % denominator);
    let half = (remainder * 2).cmp(&denominator);
    let up = match rounding {
        0 if remainder != 0 => return Err(5),
        0 | 1 => false,
        2 => remainder != 0,
        3 => half.is_ge(),
        4 => half.is_gt() || half.is_eq() && quotient % 2 == 1,
        5 => negative && remainder != 0,
        6 => !negative && remainder != 0,
        _ => unreachable!("{rounding}"),
    };
    let value = quotient + i128::from(up);
    let digits = format!("{value:0>width$}", width = scale + 1);
    let (whole, fraction) = digits.split_at(digits.len() - scale);
    let sign = if negative && value != 0 { "-" } else { "" };
    let point = if scale > 0 { "." } else { "" };
    Ok(format!("{sign}{whole}{point}{fraction}"))
}

fn referenced(op: &str, left: &str, right: &str, scale: u32, rounding: u32) -> Case {
    let expected = reference(op, left, right, scale, rounding);
    expecting(op, left, right, i64::from(scale), rounding, expected)
}

/// One consumer whose `main` returns the one-based number of its first failing
/// case, so every engine reports the same diagnosis.
fn consumer(cases: &[Case]) -> String {
    let mut source = String::from(
        "module consumer.app;\nuse type @id(\"std.decimal.value\") from std.decimal as Decimal;\n",
    );
    for (id, name) in [
        ("add", "add"),
        ("divide", "divide"),
        ("inspect", "inspect"),
        ("is-canonical", "is_canonical"),
        ("multiply", "multiply"),
        ("order", "order"),
        ("parse", "parse"),
        ("scale-of", "scale_of"),
        ("subtract", "subtract"),
    ] {
        source.push_str(&format!(
            "use function @id(\"std.decimal.{id}\") from std.decimal as {name};\n"
        ));
    }
    source.push_str(
        r#"
@id("consumer.same")
fn same(left: borrow Slice<u8>, right: borrow Slice<u8>) -> bool
{
    let length = byte_len(left);
    let mut index = 0usize;
    let mut equal = length == byte_len(right);
    while index < length && equal {
        let first = match byte_get(left, index) { Option::Some { value } => value, Option::None {} => 0u8, };
        let second = match byte_get(right, index) { Option::Some { value } => value, Option::None {} => 1u8, };
        equal = first == second;
        index = index + 1usize;
        0
    }
    equal
}

@id("consumer.verdict")
fn verdict(value: borrow Decimal, expected: borrow Slice<u8>, code: usize) -> i64
{
    match borrow value { Decimal { text, fault } => if fault == code && same(bytes_as_slice(text), expected) && (code != 0usize || is_canonical(bytes_as_slice(text))) { 0 } else { 1 }, }
}
"#,
    );
    let mut checks = String::new();
    for (index, case) in cases.iter().enumerate() {
        source.push_str(&format!(
            "\n@id(\"consumer.case-{index}\")\nfn case_{index}() -> i64\n{{\n    {}\n}}\n",
            case.body
        ));
        checks.push_str(&format!(
            "    if failed == 0 && case_{index}() != 0 {{ failed = {}; }}\n",
            index + 1
        ));
    }
    source.push_str(&format!(
        "\n@id(\"consumer.main\")\nfn main() -> i64\n{{\n    let mut failed = 0;\n{checks}    failed\n}}\n"
    ));
    format::canonical(&semaprax::parse(&source, "signed-decimal-consumer.spx").unwrap())
}

fn assert_cases(engine: &str, cases: &[Case], value: i64) {
    let failed = usize::try_from(value).ok().and_then(|n| n.checked_sub(1));
    let label = failed.and_then(|index| cases.get(index)).map(|c| &c.label);
    assert_eq!(value, 0, "{engine}: case {label:?} failed");
}

fn run_everywhere(label: &'static str, cases: Vec<Case>) {
    std::thread::Builder::new()
        .stack_size(COMPILER_STACK_BYTES)
        .spawn(move || {
            for program in cases.chunks(CASES_PER_PROGRAM) {
                run_program(label, program);
            }
        })
        .unwrap()
        .join()
        .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
}

fn run_program(label: &str, cases: &[Case]) {
    let scratch = temporary(label);
    std::fs::create_dir_all(scratch.join("src")).unwrap();
    std::fs::write(
        scratch.join("semaprax.toml"),
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"signed-decimal-consumer\"\nversion = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n\n[modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = []\n\n[dependencies]\nstd.decimal = \"=0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        scratch.join("src/tests.spx"),
        "module consumer.tests;\n\n@id(\"consumer.tests.main\")\nfn main() -> i64\n{\n    0\n}\n",
    )
    .unwrap();
    std::fs::write(scratch.join("src/app.spx"), consumer(cases)).unwrap();
    project::with_authenticated_project(&scratch.join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        let options = project::ProjectExecutionOptions::new(1_048_576, 160_000_000).unwrap();
        let entry = snapshot.execute_entry(&options)?;
        assert_cases(
            "interpreter",
            cases,
            interpreter_i64(entry.outcome(), label),
        );
        let program = snapshot.entry_program();
        let c = codegen::emit_hir_c(program).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            let binary = scratch.join(format!("signed{optimization}"));
            compile_c(&c, &binary, optimization);
            assert_cases(optimization, cases, run_and_capture_i64(&binary));
        }
        let module = wasm::emit_resolved_module(program).map_err(|error| vec![error])?;
        std::fs::write(scratch.join("signed.wasm"), module).unwrap();
        // The digits of one operation and its text are the most it keeps alive.
        std::fs::write(
            scratch.join("signed.mjs"),
            wasm_conformance_js("signed.wasm", 2, 0, None),
        )
        .unwrap();
        let node = Command::new("node")
            .arg("signed.mjs")
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(
            node.status.success(),
            "Core Wasm {label}: {}",
            String::from_utf8_lossy(&node.stderr)
        );
        Ok(())
    })
    .unwrap();
    std::fs::remove_dir_all(scratch).unwrap();
}

/// Pins the reference itself to hand-computed values.
#[test]
fn reference_rounds_ties_on_both_sides_of_zero() {
    for (rounding, positive, negative) in [
        (1, "2", "-2"),
        (2, "3", "-3"),
        (3, "3", "-3"),
        (4, "2", "-2"),
        (5, "2", "-3"),
        (6, "3", "-2"),
    ] {
        for (input, expected) in [("2.5", positive), ("-2.5", negative)] {
            assert_eq!(
                reference("parse", input, "0", 0, rounding).as_deref(),
                Ok(expected),
                "{input} under {rounding}"
            );
        }
    }
    assert_eq!(reference("parse", "2.5", "0", 0, 0), Err(5));
    assert_eq!(
        reference("parse", "-0.4", "0", 0, 1).as_deref(),
        Ok("0"),
        "no negative zero"
    );
    assert_eq!(reference("divide", "-1", "8", 2, 4).as_deref(), Ok("-0.12"));
}

#[test]
fn every_rounding_policy_matches_the_reference_on_every_engine() {
    let mut cases = Vec::new();
    for rounding in 0..=6 {
        for value in ["2.5", "-2.5", "3.5", "-3.5"] {
            cases.push(referenced("parse", value, "0", 0, rounding));
        }
        cases.push(referenced("divide", "-7", "16", 3, rounding));
        cases.push(referenced("multiply", "-0.05", "0.1", 2, rounding));
    }
    run_everywhere("signed-decimal-rounding", cases);
}

#[test]
fn arithmetic_beyond_64_bits_matches_the_reference_on_every_engine() {
    let wide = "18446744073709551616.25";
    let low = "-9223372036854775809.5";
    // Seven times this divisor, less one: the leading digits suggest 7, so the
    // division must add one divisor back.
    let (near, divisor) = ("7000000000000069992", "1000000000000009999");
    let cases = vec![
        referenced("add", wide, low, 2, 0),
        referenced("add", low, wide, 1, 4),
        referenced("add", "-0.5", "0.5", 1, 0),
        referenced("subtract", low, wide, 2, 0),
        referenced("subtract", "1000000000000000000000", "0.001", 3, 0),
        referenced("multiply", "4294967296.5", "-12345678901.25", 3, 0),
        referenced("multiply", wide, "-3.5", 1, 3),
        referenced("multiply", "-0", wide, 2, 0),
        referenced("divide", wide, "-3.5", 10, 4),
        referenced(
            "divide",
            "1234567890123456789012",
            "-9876543210987654321",
            8,
            5,
        ),
        referenced("divide", near, divisor, 3, 1),
        referenced("divide", near, divisor, 0, 4),
        referenced("divide", "0.0001", "-250", 2, 5),
        referenced("parse", "-00123.450", "0", 1, 4),
    ];
    run_everywhere("signed-decimal-wide", cases);
}

#[test]
fn digit_limits_and_refusals_are_identical_on_every_engine() {
    let nines = |count| "9".repeat(count);
    let power = |zeros| format!("1{}", "0".repeat(zeros));
    // (10^32 - 1)^2 = 10^64 - 2 * 10^32 + 1.
    let square = format!("{}8{}1", nines(31), "0".repeat(31));
    let smallest = format!("0.{}1", "0".repeat(62));
    let cases = vec![
        expecting("multiply", &nines(32), &nines(32), 0, 0, Ok(square.clone())),
        expecting("divide", &square, &nines(32), 0, 0, Ok(nines(32))),
        expecting("multiply", &nines(33), &nines(33), 0, 0, Err(2)),
        expecting("add", &nines(63), "1", 0, 0, Ok(power(63))),
        expecting("add", &nines(64), "1", 0, 0, Err(2)),
        expecting("subtract", &nines(64), &nines(64), 0, 0, Ok("0".into())),
        expecting(
            "parse",
            &format!("{}.9", nines(63)),
            "0",
            0,
            3,
            Ok(power(63)),
        ),
        expecting(
            "divide",
            "1",
            "3",
            63,
            1,
            Ok(format!("0.{}", "3".repeat(63))),
        ),
        expecting("divide", "1", &smallest, 0, 0, Ok(power(63))),
        expecting("divide", "1", &smallest, 1, 0, Err(2)),
        expecting("divide", "0", "0.00", 2, 4, Err(4)),
        expecting("divide", "1e3", "0", 2, 4, Err(1)),
        expecting("add", "1", &nines(65), 0, 0, Err(2)),
        expecting("parse", "1", "0", 2, 7, Err(3)),
        // A refused scale must not overflow before the fault is settled.
        expecting("add", "1", "1", i64::MAX, 4, Err(3)),
        expecting("multiply", "1", "1", i64::MIN, 4, Err(3)),
        expecting("divide", "1", "1", i64::MIN, 4, Err(3)),
    ];
    run_everywhere("signed-decimal-limits", cases);
}

#[test]
fn inspection_and_order_are_identical_on_every_engine() {
    let mut cases = [
        "", "-", "+1", "1.", ".5", "1.2.3", "--1", "1e3", " 1", "1,5",
    ]
    .into_iter()
    .map(|text| observing("inspect(left) == 1usize", text, "0"))
    .collect::<Vec<_>>();
    cases.extend([
        observing("inspect(left) == 2usize", &"0".repeat(65), "0"),
        observing("inspect(left) == 2usize", &"x".repeat(67), "0"),
        observing("inspect(left) == 0usize", "-000.0", "0"),
        observing("!is_canonical(left)", "-0.0", "0"),
        observing("!is_canonical(left)", "01", "0"),
        observing("is_canonical(left)", "-0.10", "0"),
        observing("scale_of(left) == 3", "-1.250", "0"),
        observing("order(left, right) == 0", "-0.00", "0"),
        observing("order(left, right) == 0", "1.50", "01.5"),
        observing("order(left, right) == 1", "-2", "-10"),
        observing("order(left, right) == -1", "-0.1", "0.01"),
        observing(
            "order(left, right) == -1",
            "18446744073709551616.01",
            "18446744073709551616.1",
        ),
    ]);
    run_everywhere("signed-decimal-observers", cases);
}
