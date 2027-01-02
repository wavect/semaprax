//! Bounded regular expressions. `regex_oracle/cases.json` is the shared subset
//! that `regex_oracle/main.go` checks against Go's `regexp`. Every expectation is
//! written down there or here, never derived from the package under test.
use super::{
    compile_c, interpreter_i64, packages, run_and_capture_i64, run_examples_and_conformance,
    temporary, wasm_host,
};
use semaprax::{codegen, format, project, wasm};
use serde_json::Value;
use std::{path::Path, process::Command, time::Instant};

const COMPILER_STACK_BYTES: usize = 16 * 1024 * 1024;
/// One path admits 2,097,152 owned bytes; a replacement is charged 255,008.
const CASES_PER_PROGRAM: usize = 6;
/// Pattern, rows, machine and output of each settled case.
const LIVE_BYTES: usize = 8;
const SHARED: &str = include_str!("regex_oracle/cases.json");

#[test]
fn regex_executes_on_all_three_backends() {
    run_examples_and_conformance(
        packages()
            .into_iter()
            .filter(|package| package.module == "std.regex")
            .collect(),
    );
}

const HELPERS: &str = r#"module consumer.app;
use type @id("std.regex.content") from std.regex as Content;
use type @id("std.regex.matches") from std.regex as Matches;
use type @id("std.regex.pattern") from std.regex as Pattern;
use function @id("std.regex.capture-end") from std.regex as capture_end;
use function @id("std.regex.capture-start") from std.regex as capture_start;
use function @id("std.regex.compile") from std.regex as compile;
use function @id("std.regex.field-count") from std.regex as field_count;
use function @id("std.regex.field-end") from std.regex as field_end;
use function @id("std.regex.field-start") from std.regex as field_start;
use function @id("std.regex.find-all") from std.regex as find_all;
use function @id("std.regex.match-count") from std.regex as match_count;
use function @id("std.regex.match-fault") from std.regex as match_fault;
use function @id("std.regex.match-fault-offset") from std.regex as match_fault_offset;
use function @id("std.regex.pattern-fault") from std.regex as pattern_fault;
use function @id("std.regex.pattern-fault-offset") from std.regex as pattern_fault_offset;
use function @id("std.regex.replace-all") from std.regex as replace_all;
use function @id("std.regex.work-used") from std.regex as work_used;

@id("consumer.captured")
fn captured(matches: borrow Matches, index: i64, group: i64, start: i64, end: i64) -> bool
{
    capture_start(matches, index, group) == start && capture_end(matches, index, group) == end
}

@id("consumer.field")
fn field(matches: borrow Matches, index: i64, start: i64, end: i64) -> bool
{
    field_start(matches, index) == start && field_end(matches, index) == end
}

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

@id("consumer.contains")
fn contains(content: borrow Content, expected: borrow Slice<u8>) -> bool
{
    match borrow content { Content { data, fault } => fault == 0 && same(bytes_as_slice(data), expected), }
}

@id("consumer.replace-fault")
fn replace_fault(content: borrow Content) -> i64
{
    match borrow content { Content { data, fault } => if byte_len(bytes_as_slice(data)) == 0usize { fault } else { 0 - 1 }, }
}
"#;

struct Case {
    label: String,
    /// The body of one `fn() -> i64` that returns zero on success.
    body: String,
}

/// Bind `bytes` as the named view `name`.
fn view(name: &str, bytes: &[u8]) -> String {
    // An empty view is the empty range of a one-byte array.
    let items = if bytes.is_empty() {
        vec!["0u8".to_owned()]
    } else {
        bytes.iter().map(|byte| format!("{byte}u8")).collect()
    };
    format!(
        "let {name}_raw = [{}]; let {name}_whole = array_as_slice({name}_raw); let {name} = byte_range({name}_whole, 0usize, {}usize); ",
        items.join(", "),
        bytes.len()
    )
}

fn case(label: &str, pattern: &[u8], text: &[u8], rest: &str, holds: &str) -> Case {
    Case {
        label: format!("{label} {:?}", String::from_utf8_lossy(pattern)),
        body: format!(
            "{}{}let pattern = compile(source); {rest}if {holds} {{ 0 }} else {{ 1 }}",
            view("source", pattern),
            view("text", text)
        ),
    }
}

const SEARCH: &str = "let found = find_all(pattern, text, 65537, 8000000); ";

fn field<'a>(row: &'a Value, name: &str) -> &'a str {
    row[name].as_str().unwrap()
}

fn rows<'a>(shared: &'a Value, name: &str) -> &'a [Value] {
    shared[name].as_array().unwrap()
}

fn find_case(row: &Value) -> Case {
    let expected = rows(row, "expected");
    let mut holds = format!(
        "match_fault(found) == 0 && match_count(found) == {}",
        expected.len()
    );
    for (index, spans) in expected.iter().enumerate() {
        for (group, span) in spans.as_array().unwrap().chunks(2).enumerate() {
            holds.push_str(&format!(
                " && captured(found, {index}, {group}, {}, {})",
                span[0], span[1]
            ));
        }
    }
    let (pattern, text) = (field(row, "pattern"), field(row, "text"));
    case("find", pattern.as_bytes(), text.as_bytes(), SEARCH, &holds)
}

fn replace_case(row: &Value) -> Case {
    let rest = format!(
        "{}{}let output = replace_all(pattern, text, template, 8000000); ",
        view("template", field(row, "template").as_bytes()),
        view("expected", field(row, "expected").as_bytes())
    );
    let (pattern, text) = (field(row, "pattern"), field(row, "text"));
    case(
        "replace",
        pattern.as_bytes(),
        text.as_bytes(),
        &rest,
        "contains(output, expected)",
    )
}

fn split_case(row: &Value) -> Case {
    let (pattern, text) = (field(row, "pattern"), field(row, "text"));
    let expected = rows(row, "expected");
    let mut holds = format!("field_count(found) == {}", expected.len());
    let mut from = 0;
    for (index, piece) in expected.iter().enumerate() {
        // Every non-empty piece of the fixture occurs once after its predecessor,
        // and an empty piece ends the text.
        let piece = piece.as_str().unwrap();
        let start = if piece.is_empty() {
            text.len()
        } else {
            from + text[from..].find(piece).unwrap()
        };
        from = start + piece.len();
        holds.push_str(&format!(" && field(found, {index}, {start}, {from})"));
    }
    case("split", pattern.as_bytes(), text.as_bytes(), SEARCH, &holds)
}

/// One consumer whose `main` returns the one-based number of the first failing
/// case, so every engine reports the same diagnosis.
fn consumer(cases: &[Case]) -> String {
    let mut source = HELPERS.to_owned();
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
    format::canonical(&semaprax::parse(&source, "regex-consumer.spx").unwrap())
}

fn assert_cases(engine: &str, cases: &[Case], value: i64) {
    let failed = usize::try_from(value).ok().and_then(|n| n.checked_sub(1));
    let label = failed.and_then(|index| cases.get(index)).map(|c| &c.label);
    assert_eq!(value, 0, "{engine}: case {label:?} failed");
}

fn run_everywhere(label: &'static str, cases: Vec<Case>, measure: bool) {
    std::thread::Builder::new()
        .stack_size(COMPILER_STACK_BYTES)
        .spawn(move || {
            for cases in cases.chunks(CASES_PER_PROGRAM) {
                run_program(label, cases, measure);
            }
        })
        .unwrap()
        .join()
        .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
}

fn run_program(label: &str, cases: &[Case], measure: bool) {
    let scratch = temporary(label);
    std::fs::create_dir_all(scratch.join("src")).unwrap();
    std::fs::write(
        scratch.join("semaprax.toml"),
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"regex-consumer\"\nversion = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n\n[modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = []\n\n[dependencies]\nstd.regex = \"=0.1.0\"\n",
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
        let started = Instant::now();
        let entry = snapshot.execute_entry(&options)?;
        let elapsed = started.elapsed();
        assert_cases(
            "interpreter",
            cases,
            interpreter_i64(entry.outcome(), label),
        );
        if measure {
            println!("{label}: interpreter {elapsed:?}");
        }
        let program = snapshot.entry_program();
        let c = codegen::emit_hir_c(program).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            let binary = scratch.join(format!("regex{optimization}"));
            compile_c(&c, &binary, optimization);
            let started = Instant::now();
            let value = run_and_capture_i64(&binary);
            let elapsed = started.elapsed();
            assert_cases(optimization, cases, value);
            if measure {
                println!("{label}: native {optimization} process {elapsed:?}");
            }
        }
        let module = wasm::emit_resolved_module(program).map_err(|error| vec![error])?;
        std::fs::write(scratch.join("regex.wasm"), module).unwrap();
        std::fs::write(
            scratch.join("regex.mjs"),
            wasm_host::wasm_conformance_js("regex.wasm", LIVE_BYTES, 0, None),
        )
        .unwrap();
        let started = Instant::now();
        let node = Command::new("node")
            .arg("regex.mjs")
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(
            node.status.success(),
            "Core Wasm {label}: {}",
            String::from_utf8_lossy(&node.stderr)
        );
        if measure {
            println!(
                "{label}: Node process, all Core Wasm runs {:?}",
                started.elapsed()
            );
        }
        Ok(())
    })
    .unwrap();
    std::fs::remove_dir_all(scratch).unwrap();
}

#[test]
fn shared_cases_match_on_every_engine() {
    let shared: Value = serde_json::from_str(SHARED).unwrap();
    let mut cases = Vec::new();
    cases.extend(rows(&shared, "find").iter().map(find_case));
    cases.extend(rows(&shared, "replace").iter().map(replace_case));
    cases.extend(rows(&shared, "split").iter().map(split_case));
    run_everywhere("regex-shared", cases, false);
}

#[test]
#[ignore = "requires a Go toolchain; uses only its standard library"]
fn shared_cases_agree_with_go_regexp() {
    let oracle =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/project/standard_library/regex_oracle");
    let output = Command::new("go")
        .args(["run", "main.go", "cases.json"])
        .env("GO111MODULE", "off")
        .env("GOTOOLCHAIN", "local")
        .current_dir(oracle)
        .output()
        .expect("the Go toolchain starts");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn refused_patterns_have_stable_codes_and_offsets() {
    let long = "a".repeat(1_025);
    let groups = "()".repeat(16);
    let cases: &[(&[u8], i64, i64)] = &[
        (b"a\xff", 1, 1),
        (b"*\xff", 1, 1),
        (b"\xed\xa0\x80", 1, 0),
        (long.as_bytes(), 2, 1_024),
        (groups.as_bytes(), 2, 30),
        (b"a{1001}", 2, 1),
        (b"(?:a{100}){100}", 2, 10),
        (b"(", 3, 1),
        (b")", 3, 0),
        (b"*a", 3, 0),
        (b"a**", 3, 2),
        (b"a|+", 3, 2),
        (b"a{3,2}", 3, 1),
        (b"a{,2}", 3, 1),
        (b"[a", 3, 2),
        (b"[b-a]", 3, 1),
        (b"[a-c-e]", 3, 4),
        (b"\\", 3, 1),
        (b"\\x{110000}", 3, 0),
        (b"\\xg0", 3, 0),
        (b"(a)\\1", 4, 3),
        (b"\\pL", 4, 0),
        (b"(?=a)", 4, 0),
        (b"(?i)a", 4, 0),
        (b"(?P<n>a)", 4, 0),
        (b"[[:alpha:]]", 4, 1),
        (b"a]", 4, 1),
    ];
    let cases = cases
        .iter()
        .map(|(pattern, code, offset)| {
            let rest = "let found = find_all(pattern, text, 1, 1000); ";
            let holds = format!("pattern_fault(pattern) == {code} && pattern_fault_offset(pattern) == {offset} && match_fault(found) == 9 && match_count(found) == 0");
            case("refusal", pattern, b"a", rest, &holds)
        })
        .collect();
    run_everywhere("regex-refusals", cases, false);
}

#[test]
fn repeated_suffix_search_scales_and_refuses_exhaustion_on_every_engine() {
    // The preferred branch requires a literal missing from both texts.
    let body = r#"
    let source = str"(a.*z)|(a)";
    let small_text = str"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let large_text = str"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let pattern = compile(str_as_bytes(source));
    let small = find_all(pattern, str_as_bytes(small_text), 129, 100000);
    let large = find_all(pattern, str_as_bytes(large_text), 129, 100000);
    let mut index = 0;
    let mut spans = true;
    while index < 128 {
        spans = spans && capture_start(large, index, 0) == index && capture_end(large, index, 0) == index + 1 && capture_start(large, index, 1) == -1 && capture_start(large, index, 2) == index && capture_end(large, index, 2) == index + 1;
        index = index + 1;
        0
    }
    let short = find_all(pattern, str_as_bytes(large_text), 129, work_used(large) - 1);
    let low = find_all(pattern, str_as_bytes(large_text), 129, 1);
    let exhausted = match_fault(short) == 6 && match_count(short) == 0 && match_fault(low) == 6 && match_count(low) == 0;
    let scaled = work_used(large) < work_used(small) * 3;
    let shape = match_fault(small) == 0 && match_count(small) == 64 && match_fault(large) == 0 && match_count(large) == 128;
    if spans && exhausted && scaled && shape { 0 } else { 1 }
"#;
    run_everywhere(
        "regex-suffix",
        vec![Case {
            label: "absent literal, captures and work limits".into(),
            body: body.into(),
        }],
        false,
    );
}

#[test]
fn exhausted_searches_publish_no_partial_result() {
    let find = |limit: i64, work: i64| {
        format!("let found = find_all(pattern, text, {limit}, {work}); let count = match_count(found); let first = capture_start(found, 0, 0); ")
    };
    let replace = |template: &[u8], work: i64| {
        format!(
            "{}let output = replace_all(pattern, text, template, {work}); ",
            view("template", template)
        )
    };
    let none = |code: i64| format!("match_fault(found) == {code} && count == 0 && first == 0 - 1");
    let many = [b'a'; 300];
    let cases = vec![
        // A zero-width match reached after scanning must advance from its own end.
        case(
            "empty at end",
            b"$",
            b"abc",
            "let one = find_all(pattern, text, 1, 1000); let both = find_all(pattern, text, 2, 1000); ",
            "match_fault(both) == 0 && match_count(both) == 1 && captured(both, 0, 0, 3, 3) && work_used(one) == work_used(both)",
        ),
        // The first matches are found long before the work runs out.
        case("work", b"a", &many, &find(300, 2_000), &none(6)),
        // Nested repetition stays linear: backtracking would need 2^300 steps.
        case(
            "nested repetition",
            b"(a*)*b",
            &many,
            &find(1, 200_000),
            "match_fault(found) == 0 && count == 0 && first == 0 - 1",
        ),
        case("work range", b"a", b"a", &find(1, 8_000_001), &none(9)),
        case("negative limit", b"a", b"a", &find(-1, 1_000), &none(9)),
        case(
            "text encoding",
            b"a",
            b"aa\xc0\x80",
            &find(9, 1_000),
            &format!("{} && match_fault_offset(found) == 2", none(1)),
        ),
        case(
            "match limit",
            b"a",
            &many,
            &find(2, 8_000_000),
            "match_fault(found) == 0 && count == 2 && first == 0",
        ),
        case(
            "output size",
            b"a",
            &many,
            &replace(&many, 8_000_000),
            "replace_fault(output) == 7",
        ),
        case(
            "template name",
            b"a",
            b"a",
            &replace(b"$name", 1_000),
            "replace_fault(output) == 8",
        ),
        case(
            "template group",
            b"(a)",
            b"a",
            &replace(b"$2", 1_000),
            "replace_fault(output) == 8",
        ),
    ];
    run_everywhere("regex-exhaustion", cases, false);
}

/// Prints timings for 64 records of one extraction; it makes no speed claim.
#[test]
#[ignore = "prints matched timing; run after the correctness gates"]
fn record_extraction_measurement() {
    let text = (0..64)
        .map(|row| format!("id={row:02};name=Zoë\n"))
        .collect::<String>();
    let cases = vec![case(
        "records",
        "(\\w+)=([^;\\n]*)".as_bytes(),
        text.as_bytes(),
        SEARCH,
        "match_fault(found) == 0 && match_count(found) == 128 && work_used(found) > 0",
    )];
    run_everywhere("regex-measured", cases, true);
}
