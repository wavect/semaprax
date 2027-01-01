//! Exact signed integers as decimal text. Every expected value comes from Node's
//! `BigInt`, which shares no code with the package's digit loops, or is a
//! literal. A consumer compares exact bytes, so canonical form is part of every
//! case.
use super::{
    compile_c, interpreter_i64, package_sources, packages, run_and_capture_i64,
    run_examples_and_conformance, temporary, wasm_host::wasm_conformance_js,
};
use semaprax::{codegen, format, graph, project, wasm};
use std::process::Command;

const COMPILER_STACK_BYTES: usize = 16 * 1024 * 1024;
/// One path admits 32 Bytes allocations; cases declare an upper estimate.
const ALLOCATIONS_PER_PROGRAM: usize = 30;
const CASES_PER_PROGRAM: usize = 14;
const LIVE_BYTES: usize = 6;
/// 2^240, the number of subsets of a 240-element set.
const SUBSETS_OF_240: &str =
    "1766847064778384329583297500742918515827483896875618958121606201292619776";

/// Reads `[operation, left, right]` rows and prints one row of texts for each.
/// It also checks the division identity, the remainder bound and the remainder
/// sign on its own results, which the consumer then matches byte for byte.
const ORACLE: &str = r#"
const assert = require("node:assert/strict");
const abs = value => value < 0n ? -value : value;
const rows = JSON.parse(process.argv[1]).map(([operation, left, right]) => {
  const a = BigInt(left), b = BigInt(right);
  switch (operation) {
    case "parse": return [a];
    case "add": return [a + b];
    case "subtract": return [a - b];
    case "multiply": return [a * b];
    case "compare": return [a < b ? -1 : a > b ? 1 : 0];
    case "power": return [a ** b];
    case "divrem": {
      const quotient = a / b, remainder = a % b;
      assert.equal(b * quotient + remainder, a);
      assert.ok(abs(remainder) < abs(b));
      assert.ok(remainder === 0n || (remainder < 0n) === (a < 0n));
      return [quotient, remainder, a];
    }
    // Partitions of `left` elements into two and three blocks, by recurrence:
    // independent of the inclusion-exclusion sum the consumer evaluates.
    case "partitions": {
      let two = 0n, three = 0n;
      for (let n = 2n; n <= a; ++n) { three = 3n * three + two; two = 2n * two + 1n; }
      return [three, 6n * three];
    }
    default: throw new Error(operation);
  }
});
process.stdout.write(JSON.stringify(rows.map(row => row.map(String))));
"#;

const SUPPORT: &str = r#"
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

@id("consumer.gives")
fn gives(value: borrow Integer, expected: borrow Slice<u8>, code: usize) -> bool
{
    match borrow value { Integer { text, fault } => fault == code && same(bytes_as_slice(text), expected), }
}

@id("consumer.divides")
fn divides(value: borrow Division, whole: borrow Slice<u8>, rest: borrow Slice<u8>, code: usize) -> bool
{
    match borrow value { Division { quotient, remainder, fault } => fault == code && same(bytes_as_slice(quotient), whole) && same(bytes_as_slice(remainder), rest), }
}

@id("consumer.totals")
fn totals(left: borrow Slice<u8>, right: borrow Slice<u8>, expected: borrow Slice<u8>) -> bool
{
    let total = add(left, right);
    gives(total, expected, 0usize)
}

@id("consumer.extends")
fn extends(product: borrow Integer, rest: borrow Slice<u8>, expected: borrow Slice<u8>) -> bool
{
    match borrow product { Integer { text, fault } => fault == 0usize && totals(bytes_as_slice(text), rest, expected), }
}

@id("consumer.rebuilds")
fn rebuilds(whole: borrow Slice<u8>, rest: borrow Slice<u8>, divisor: borrow Slice<u8>, dividend: borrow Slice<u8>) -> bool
{
    let product = multiply(divisor, whole);
    extends(product, rest, dividend)
}

@id("consumer.restores")
fn restores(value: borrow Division, divisor: borrow Slice<u8>, dividend: borrow Slice<u8>) -> bool
{
    match borrow value { Division { quotient, remainder, fault } => fault == 0usize && rebuilds(bytes_as_slice(quotient), bytes_as_slice(remainder), divisor, dividend), }
}
"#;

/// Maps of 150 elements onto 3 labels: 3^150 - 3 * 2^150 + 3. A refused step
/// leaves an empty text, which the next step refuses in turn.
const SURJECTIONS: &str = r#"
@id("consumer.surjections")
fn surjections(threes: borrow Slice<u8>, twos: borrow Slice<u8>, minus_three: borrow Slice<u8>) -> Integer
{
    let maps = multiply(threes, threes);
    let pairs = multiply(twos, twos);
    let pairs_view = bytes_as_slice(pairs.text);
    let missing = multiply(pairs_view, minus_three);
    let maps_view = bytes_as_slice(maps.text);
    let missing_view = bytes_as_slice(missing.text);
    add(maps_view, missing_view)
}

@id("consumer.corrected")
fn corrected(threes: borrow Slice<u8>, twos: borrow Slice<u8>, minus_three: borrow Slice<u8>, three: borrow Slice<u8>) -> Integer
{
    let partial = surjections(threes, twos, minus_three);
    let partial_view = bytes_as_slice(partial.text);
    add(partial_view, three)
}
"#;

struct Case {
    label: String,
    body: String,
    allocations: usize,
}

struct Query {
    operation: &'static str,
    left: String,
    right: String,
    /// Also rebuild the dividend inside the consumer.
    restore: bool,
}

fn query(operation: &'static str, left: impl Into<String>, right: impl Into<String>) -> Query {
    Query {
        operation,
        left: left.into(),
        right: right.into(),
        restore: false,
    }
}

fn restoring(left: impl Into<String>, right: impl Into<String>) -> Query {
    Query {
        restore: true,
        ..query("divrem", left, right)
    }
}

fn oracle(queries: &[Query]) -> Vec<Vec<String>> {
    let rows = queries
        .iter()
        .map(|query| [query.operation, &query.left, &query.right])
        .collect::<Vec<_>>();
    let output = Command::new("node")
        .args(["-e", ORACLE, &serde_json::to_string(&rows).unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "BigInt reference: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let answers: Vec<Vec<String>> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(answers.len(), queries.len());
    answers
}

fn slice(name: &str, text: &str) -> String {
    format!("let {name}_text = str\"{text}\"; let {name} = str_as_bytes({name}_text); ")
}

fn operands(left: &str, right: &str) -> String {
    slice("left", left) + &slice("right", right)
}

fn call(operation: &str) -> String {
    if operation == "parse" {
        "parse(left)".into()
    } else {
        format!("{operation}(left, right)")
    }
}

fn referenced(queries: &[Query]) -> Vec<Case> {
    queries
        .iter()
        .zip(oracle(queries))
        .map(|(query, answer)| {
            let Query {
                operation,
                left,
                right,
                restore,
            } = query;
            let mut body = operands(left, right);
            let call = call(operation);
            let allocations = match *operation {
                "compare" => {
                    body += &format!("if {call} == {} {{ 0 }} else {{ 1 }}", answer[0]);
                    0
                }
                "divrem" => {
                    body += &slice("whole", &answer[0]);
                    body += &slice("rest", &answer[1]);
                    body += &slice("dividend", &answer[2]);
                    body += &format!("let value = {call}; ");
                    let also = if *restore {
                        " && restores(value, right, dividend)"
                    } else {
                        ""
                    };
                    body += &format!(
                        "if divides(value, whole, rest, 0usize){also} {{ 0 }} else {{ 1 }}"
                    );
                    if *restore {
                        10
                    } else {
                        4
                    }
                }
                _ => {
                    body += &slice("expected", &answer[0]);
                    body += &format!(
                        "let value = {call}; if gives(value, expected, 0usize) {{ 0 }} else {{ 1 }}"
                    );
                    3
                }
            };
            Case {
                label: format!("{operation} {left} {right} -> {answer:?}"),
                body,
                allocations,
            }
        })
        .collect()
}

/// A refusal reports `code` and publishes no text in any result owner.
fn refused(operation: &str, left: &str, right: &str, code: usize) -> Case {
    let call = call(operation);
    let (check, allocations) = match operation {
        "compare" => (format!("if {call} == 2 {{ 0 }} else {{ 1 }}"), 0),
        "divrem" => (
            format!(
                "let value = {call}; if divides(value, none, none, {code}usize) {{ 0 }} else {{ 1 }}"
            ),
            4,
        ),
        _ => (
            format!("let value = {call}; if gives(value, none, {code}usize) {{ 0 }} else {{ 1 }}"),
            3,
        ),
    };
    Case {
        label: format!("{operation} `{left}` `{right}` refused with {code}"),
        body: operands(left, right) + &slice("none", "") + &check,
        allocations,
    }
}

/// One consumer whose `main` returns the one-based number of its first failing
/// case, so every engine reports the same diagnosis.
fn consumer(cases: &[Case], support: &str) -> String {
    let mut source = String::from(
        "module consumer.app;\nuse type @id(\"std.bigint.division\") from std.bigint as Division;\nuse type @id(\"std.bigint.value\") from std.bigint as Integer;\n",
    );
    for name in ["add", "compare", "divrem", "multiply", "parse", "subtract"] {
        source.push_str(&format!(
            "use function @id(\"std.bigint.{name}\") from std.bigint as {name};\n"
        ));
    }
    source.push_str(SUPPORT);
    source.push_str(support);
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
    let canonical = format::canonical(&semaprax::parse(&source, "bigint-consumer.spx").unwrap());
    let reparsed = semaprax::parse(&canonical, "bigint-consumer.spx").unwrap();
    assert_eq!(format::canonical(&reparsed), canonical);
    canonical
}

fn assert_cases(engine: &str, cases: &[Case], value: i64) {
    let failed = usize::try_from(value).ok().and_then(|n| n.checked_sub(1));
    let label = failed.and_then(|index| cases.get(index)).map(|c| &c.label);
    assert_eq!(value, 0, "{engine}: case {label:?} failed");
}

fn on_compiler_stack(work: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(COMPILER_STACK_BYTES)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
}

fn run_everywhere(label: &'static str, cases: Vec<Case>, support: &'static str) {
    on_compiler_stack(move || {
        let mut start = 0;
        while start < cases.len() {
            let mut end = start + 1;
            let mut allocations = cases[start].allocations;
            while end < cases.len()
                && end - start < CASES_PER_PROGRAM
                && allocations + cases[end].allocations <= ALLOCATIONS_PER_PROGRAM
            {
                allocations += cases[end].allocations;
                end += 1;
            }
            run_program(label, &cases[start..end], support);
            start = end;
        }
    });
}

fn write_consumer(scratch: &std::path::Path, cases: &[Case], support: &str) -> std::path::PathBuf {
    std::fs::create_dir_all(scratch.join("src")).unwrap();
    std::fs::write(
        scratch.join("semaprax.toml"),
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"bigint-consumer\"\nversion = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n\n[modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = []\n\n[dependencies]\nstd.bigint = \"=0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        scratch.join("src/tests.spx"),
        "module consumer.tests;\n\n@id(\"consumer.tests.main\")\nfn main() -> i64\n{\n    0\n}\n",
    )
    .unwrap();
    std::fs::write(scratch.join("src/app.spx"), consumer(cases, support)).unwrap();
    scratch.join("semaprax.toml")
}

fn run_program(label: &str, cases: &[Case], support: &str) {
    let scratch = temporary(label);
    let path = write_consumer(&scratch, cases, support);
    project::with_authenticated_project(&path, |snapshot| {
        snapshot.check()?;
        assert!(snapshot
            .workspace_manifest()
            .contains("dependencies/std.bigint/0.1.0/"));
        for id in ["std.bigint.divrem", "std.bigint.value", "consumer.main"] {
            assert!(
                snapshot.semantic_graph().contains(id),
                "project graph: {id}"
            );
        }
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
            let binary = scratch.join(format!("bigint{optimization}"));
            compile_c(&c, &binary, optimization);
            assert_cases(optimization, cases, run_and_capture_i64(&binary));
        }
        let module = wasm::emit_resolved_module(program).map_err(|error| vec![error])?;
        std::fs::write(scratch.join("bigint.wasm"), module).unwrap();
        std::fs::write(
            scratch.join("bigint.mjs"),
            wasm_conformance_js("bigint.wasm", LIVE_BYTES, 0, None),
        )
        .unwrap();
        let node = Command::new("node")
            .arg("bigint.mjs")
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(
            node.status.success(),
            "Core Wasm {label}, cases {:?}: {}",
            cases.iter().map(|case| &case.label).collect::<Vec<_>>(),
            String::from_utf8_lossy(&node.stderr)
        );
        Ok(())
    })
    .unwrap();
    std::fs::remove_dir_all(scratch).unwrap();
}

fn nines(count: usize) -> String {
    "9".repeat(count)
}

fn negative(text: &str) -> String {
    format!("-{text}")
}

#[test]
fn signed_bigint_executes_on_all_three_backends() {
    let selected = packages()
        .into_iter()
        .filter(|package| package.module == "std.bigint")
        .collect::<Vec<_>>();
    assert_eq!(selected.len(), 1);
    run_examples_and_conformance(selected);
}

#[test]
fn bigint_arithmetic_matches_the_reference_on_every_engine() {
    let wide = "1234567890".repeat(9);
    let other = "9876543210987654321".repeat(4);
    let full = nines(128);
    let mut cases = referenced(&[
        query("parse", "-000", "0"),
        query("parse", format!("-{}42", "0".repeat(126)), "0"),
        query("parse", negative(&full), "0"),
        query("add", &full, "1"),
        query("add", negative(&full), negative(&full)),
        query("add", &wide, negative(&wide)),
        query("add", negative(&wide), &other),
        query("subtract", "-1", &full),
        query("subtract", &other, &wide),
        query("subtract", format!("1{}", "0".repeat(127)), "0001"),
        query("multiply", &full, negative(&full)),
        query("multiply", negative(&wide), "-0007"),
        query("multiply", "-0", &wide),
        query("compare", "-000", "0"),
        query("compare", negative(&wide), negative(&other)),
        query("compare", &wide, &other),
        query("compare", negative(&full), "1"),
        query("compare", "007", "7"),
    ]);
    // A full product has 256 digits: admitted as a result, never as an input.
    let square = &oracle(&[query("multiply", &full, &full)])[0][0];
    assert_eq!(square.len(), 256);
    cases.push(refused("parse", square, "0", 2));
    run_everywhere("bigint-arithmetic", cases, "");
}

#[test]
fn bigint_division_truncates_toward_zero_for_every_sign_pair() {
    let dividend = "1234567890".repeat(10);
    let divisor = "9876543210987654321".repeat(2);
    let signs = |text: &str| [text.to_owned(), negative(text)];
    let mut queries = Vec::new();
    for (left, right) in [("7", "3"), ("6", "3"), ("2", "5")] {
        for left in signs(left) {
            for right in signs(right) {
                queries.push(query("divrem", &left, &right));
            }
        }
    }
    for left in signs(&dividend) {
        for right in signs(&divisor) {
            queries.push(restoring(&left, &right));
        }
    }
    queries.extend([
        restoring(nines(128), negative(&nines(64))),
        query("divrem", negative(&nines(128)), "1"),
        query("divrem", nines(128), nines(128)),
        query("divrem", "-000", "-0005"),
        query("divrem", "-0000100", "007"),
        // Seven times the divisor, less one: a leading-digit estimate is high.
        query("divrem", "7000000000000069992", "1000000000000009999"),
    ]);
    run_everywhere("bigint-division", referenced(&queries), "");
}

#[test]
fn bigint_refusals_publish_no_text_on_every_engine() {
    let over = nines(129);
    let mut cases = [
        "", "-", "+1", "--1", "1-", " 1", "1 ", "1.0", "1e3", "0x1", "1_0",
    ]
    .into_iter()
    .flat_map(|text| {
        [
            refused("parse", text, "0", 1),
            refused("compare", text, "0", 2),
        ]
    })
    .collect::<Vec<_>>();
    cases.extend([
        refused("parse", &over, "0", 2),
        refused("parse", &negative(&over), "0", 2),
        refused("compare", "1", &over, 2),
        refused("add", "1", "1x", 1),
        refused("add", &over, "1", 2),
        refused("subtract", "1", &negative(&over), 2),
        refused("multiply", "-", "1", 1),
        refused("multiply", "0", &over, 2),
        refused("divrem", "1", "0", 4),
        refused("divrem", "-1", "-000", 4),
        refused("divrem", "0", "0", 4),
        refused("divrem", "1x", "3", 1),
        refused("divrem", "1", "", 1),
        refused("divrem", &over, "3", 2),
        refused("divrem", "3", &over, 2),
    ]);
    run_everywhere("bigint-refusals", cases, "");
}

/// Subsets of 240 elements, then maps of 150 elements onto 3 labels: a signed
/// sum whose sixth is the number of partitions into three blocks.
#[test]
fn bigint_counts_beyond_64_digits_cancel_exactly_on_every_engine() {
    let answers = oracle(&[
        query("power", "2", "120"),
        query("power", "3", "75"),
        query("power", "2", "75"),
        query("partitions", "150", "0"),
    ]);
    let half = &answers[0][0];
    let (threes, twos) = (&answers[1][0], &answers[2][0]);
    let (partitions, surjections) = (&answers[3][0], &answers[3][1]);
    for count in [SUBSETS_OF_240, partitions, surjections] {
        assert!(count.len() > 64, "{count}");
    }
    let subsets = Case {
        label: "2^240".into(),
        body: slice("half", half)
            + &slice("expected", SUBSETS_OF_240)
            + "let value = multiply(half, half); if gives(value, expected, 0usize) { 0 } else { 1 }",
        allocations: 3,
    };
    let maps = Case {
        label: "3^150 - 3 * 2^150 + 3".into(),
        body: slice("threes", threes)
            + &slice("twos", twos)
            + &slice("minus_three", "-3")
            + &slice("three", "3")
            + &slice("six", "6")
            + &slice("zero", "0")
            + &slice("expected", surjections)
            + &slice("blocks", partitions)
            + "let total = corrected(threes, twos, minus_three, three); let total_view = bytes_as_slice(total.text); let parts = divrem(total_view, six); if gives(total, expected, 0usize) && divides(parts, blocks, zero, 0usize) { 0 } else { 1 }",
        allocations: 22,
    };
    run_everywhere("bigint-counts", vec![subsets, maps], SURJECTIONS);
}

#[test]
fn bigint_library_round_trips_through_source_and_graph() {
    on_compiler_stack(|| {
        let package = packages()
            .into_iter()
            .find(|package| package.module == "std.bigint")
            .unwrap();
        // `package_sources` already requires canonical bytes with comments.
        let (library, _, _) = package_sources(&package);
        let source = format!(
            "{}\n@id(\"bigint.probe\")\nfn main() -> i64\n{{\n    0\n}}\n",
            library.source
        );
        let program = semaprax::check(&source, "bigint-graph.spx").unwrap();
        let canonical = format::canonical(&program);
        let reparsed = semaprax::check(&canonical, "bigint-graph.spx").unwrap();
        assert_eq!(format::canonical(&reparsed), canonical);
        assert_eq!(graph::revision(&program), graph::revision(&reparsed));

        let json = graph::to_json(&reparsed).unwrap();
        assert_eq!(graph::to_json(&reparsed).unwrap(), json);
        graph::verify_json(&reparsed, &json).unwrap();
        for id in [
            "add", "compare", "division", "divrem", "multiply", "parse", "subtract", "value",
        ] {
            assert!(json.contains(&format!("\"std.bigint.{id}\"")), "{id}");
        }
        let forged = json.replace("\"std.bigint.divrem\"", "\"std.bigint.foreign\"");
        assert_ne!(forged, json);
        assert!(graph::verify_json(&reparsed, &forged).is_err());
    });
}

/// Report the median of 11 checked, warm Core Wasm calls on one instance.
/// Peak is the live payload in the host's Bytes arena, excluding the fixed
/// module memory, immutable input fixtures, JS overhead and transient copies.
#[test]
#[ignore = "local timing, no machine-dependent threshold"]
fn bigint_wasm_cost_by_digit_count() {
    on_compiler_stack(|| {
        for digits in [8, 32, 64, 128] {
            for op in ["multiply", "divrem"] {
                let right = if op == "multiply" { digits } else { digits / 2 };
                let cases = referenced(&[query(op, negative(&nines(digits)), "7".repeat(right))]);
                let root = temporary("bigint-cost");
                let path = write_consumer(&root, &cases, "");
                project::with_authenticated_project(&path, |snapshot| {
                    snapshot.check()?;
                    let bytes = wasm::emit_resolved_module(snapshot.entry_program())
                        .map_err(|error| vec![error])?;
                    std::fs::write(root.join("cost.wasm"), bytes).unwrap();
                    let host = wasm_conformance_js("cost.wasm", LIVE_BYTES, 0, None);
                    let host = host.replace("let peak = 0;", "let peak = 0, livePeak = 0;")
                        .replace("entries.set(token, owned);", "entries.set(token, owned); livePeak = Math.max(livePeak, [...entries.values()].reduce((s,b)=>s+b.length,0));");
                    let timing = r#"
const times = [];
for (let i=0; i<11; ++i) {
    const start = process.hrtime.bigint();
    const result = linked.instance.exports.semaprax_main();
    times.push(Number(process.hrtime.bigint() - start));
    assert.equal(result, 0n);
    assert.equal(entries.size, 0);
}
assert.ok(livePeak > 0);
times.sort((a,b) => a-b);
console.log(times[5], livePeak);
"#;
                    std::fs::write(root.join("cost.mjs"), host + timing).unwrap();
                    let output = Command::new("node").arg("cost.mjs").current_dir(&root).output().unwrap();
                    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
                    println!("cost {op} {digits} {right} {}",String::from_utf8(output.stdout).unwrap().trim());
                    Ok(())
                }).unwrap();
                std::fs::remove_dir_all(root).unwrap();
            }
        }
    });
}
