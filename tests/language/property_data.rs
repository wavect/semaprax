//! `properties` over text and `Vec<i64>`: generated inputs, short
//! counterexamples and their replay by the interpreter and native code.

use semaprax::properties::{generate, reduce_counterexample, PropertyTestOptions};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

const FUNCTIONS: &str = r#"
@id("t.bytes")
fn bytes(text: borrow str) -> i64
    ensures result < 2
{
    str_len_bytes(text)
}

@id("t.total")
fn total(values: borrow Vec<i64>) -> i64
    ensures result <= 5
{
    let mut sum = 0;
    for i in 0usize..values.len() { sum += values[i]; }
    sum
}

@id("t.greet")
fn greet(name: borrow str) -> string
    ensures string_len(result) == str_len_bytes(name)
{
    let mut out = string_from_str(name);
    if str_len_bytes(name) > 3 { out += "!"; }
    out
}

@id("t.comma")
fn comma(left: own Vec<i64>, text: borrow str, flag: bool) -> bool
    ensures !(result && flag)
{
    vec_len<i64>(left) >= 0usize && str_contains(text, str",")
}

@id("t.sampled")
fn sampled(text: borrow str) -> i64
    ensures result != 3
{
    if str_contains(text, str"ab") { 3 } else { 0 }
}
"#;

const SCALARS: &str = r#"module t.p;

@id("t.scale")
fn scale(value: i64, up: bool) -> i64
    requires value != 0
    ensures result != 0
{
    if up { value * 3 } else { value / 2 }
}

@id("t.mix")
fn mix(a: i32, b: u8, c: char, d: f32, e: f64) -> bool
    ensures result || a < 100i32
{
    a < 7i32 || b > 3u8 && c != 'a' && d < 0.5f32 && e < 0.5
}

@id("t.up")
fn up(n: i64) -> i64
{
    let mut total = 0;
    let mut i = 0;
    while i < 10 { total = total + n / (n - 2); i = i + 1; }
    total
}

@id("app.main")
fn main() -> i64 { up(5) }
"#;

/// Function, reduced arguments and result.
const FAILING: [(&str, &[&str], &str); 5] = [
    ("t.bytes", &["\"\u{e9}\""], "2"),
    ("t.total", &["[1, 2, 3]"], "6"),
    ("t.greet", &["\"a\u{672c}\""], "\"a\u{672c}!\""),
    ("t.comma", &["[]", "\",\"", "true"], "true"),
    ("t.sampled", &["\"ab\""], "3"),
];

fn module(functions: &str) -> String {
    format!("module test.data;\n{functions}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    0\n}}\n")
}

fn report(source: &str, options: &PropertyTestOptions) -> String {
    let (_dir, path) = crate::probes::write_corpus(source);
    let text = generate(&path, options).unwrap();
    assert_eq!(text, generate(&path, options).unwrap(), "not deterministic");
    text
}

fn entry(source: &str, name: &str) -> Value {
    let report: Value = serde_json::from_str(&report(source, &Default::default())).unwrap();
    let functions = report["functions"].as_array().unwrap();
    let found = functions.iter().find(|entry| entry["name"] == name);
    found.unwrap_or_else(|| panic!("{report}")).clone()
}

fn arguments(found: &Value) -> Vec<String> {
    let arguments = found["arguments"].as_array().unwrap().iter();
    arguments
        .map(|argument| argument["value"].as_str().unwrap().to_owned())
        .collect()
}

/// A `main` that calls the function with the reported arguments.
fn replay(functions: &str, id: &str, arguments: &[String]) -> String {
    let mut lets = String::new();
    let mut names = Vec::new();
    for (index, argument) in arguments.iter().enumerate() {
        if argument.starts_with('"') {
            let text: String = serde_json::from_str(argument).unwrap();
            let text: String = text
                .chars()
                .map(|c| format!("\\u{{{:x}}}", c as u32))
                .collect();
            lets += &format!("    let a{index} = \"{text}\";\n");
            names.push(format!("string_as_str(a{index})"));
        } else {
            let ty = if argument.starts_with('[') {
                ": Vec<i64>"
            } else {
                ""
            };
            lets += &format!("    let a{index}{ty} = {argument};\n");
            names.push(format!("a{index}"));
        }
    }
    let name = id.trim_start_matches("t.");
    let call = names.join(", ");
    module(functions).replace(
        "    0\n}\n",
        &format!("{lets}    let result = {name}({call});\n    0\n}}\n"),
    )
}

#[test]
fn text_and_list_counterexamples_are_short_and_replay_on_both_engines() {
    for (id, expected, result) in FAILING {
        let found = entry(&module(FUNCTIONS), id.trim_start_matches("t."));
        let found = &found["counterexample"];
        assert_eq!(arguments(found), expected, "{id}: {found}");
        assert_eq!(found["result"], result, "{id}");
        let source = replay(FUNCTIONS, id, &arguments(found));
        for native in [false, true] {
            if native && !crate::backend_tools::command_available("clang") {
                continue;
            }
            let output = crate::probes::run_cli(&source, id, native);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{id} {native}");
            assert!(stderr.contains("ensures"), "{id} {native}: {stderr}");
        }
    }
}

/// The value of a text argument is the literal that `interpret` takes.
#[test]
fn a_text_counterexample_is_an_interpreter_argument() {
    let (_dir, path) = crate::probes::write_corpus(&module(FUNCTIONS));
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["interpret".as_ref(), path.as_os_str()])
        .args(["--function", "t.bytes", "--arg", "\"\u{e9}\""])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("semaprax.contract.v1"), "{stdout}");
}

#[test]
fn a_witness_reduces_text_and_lists_and_binds_the_seed() {
    let (_dir, path) = crate::probes::write_corpus(&module(FUNCTIONS));
    for (id, expected, _) in FAILING {
        let run = |seed| reduce_counterexample(&path, id, seed, 256, 1024).unwrap();
        assert_eq!(run(7), run(7), "{id}");
        let receipt: Value = serde_json::from_str(&run(7)).unwrap();
        let found = &receipt["observation"];
        assert_eq!(found["stop"], "pass_complete", "{receipt}");
        assert_eq!(arguments(&found["reduced"]), expected, "{receipt}");
    }
    // Zero probes keep the first failing input.
    let kept = reduce_counterexample(&path, "t.greet", 7, 64, 0).unwrap();
    let kept: Value = serde_json::from_str(&kept).unwrap();
    let kept = &kept["observation"];
    assert_eq!(kept["original"], kept["reduced"], "{kept}");
    assert_eq!(kept["stop"], "probe_budget");
}

#[test]
fn hostile_text_guards_failures_and_limits_are_counted() {
    let source = module(
        r#"
@id("t.cut")
fn cut(text: borrow str, end: i64) -> i64
    requires end >= 0 && end <= str_len_bytes(text)
{
    string_len(string_slice(text, 0, end))
}

@id("t.long")
fn long(text: borrow str) -> i64
    requires str_len_bytes(text) > 100
{
    0
}

@id("t.sum")
fn sum(values: borrow Vec<i64>) -> i64
{
    let mut sum = 0;
    for i in 0usize..values.len() { sum += values[i]; }
    sum
}

@id("t.repeat")
fn repeat(text: borrow str, times: i64) -> i64
{
    let mut out = "";
    for i in 0..times { out += text; }
    string_len(out)
}

@id("t.outer")
fn outer(text: borrow str) -> i64
{
    small(str_len_bytes(text))
}

@id("t.small")
fn small(n: i64) -> i64
    requires n < 5
{
    n
}
"#,
    );
    let cut = entry(&source, "cut");
    assert_eq!(cut["outcome"], "analyzed", "{cut}");
    assert!(cut["filtered_cases"].as_u64().unwrap() > 0, "{cut}");
    assert!(cut["discharged_cases"].as_u64().unwrap() > 0, "{cut}");
    // Case 1 cuts a two-byte character in half.
    let reason = cut["runtime_reasons"][0].as_str().unwrap();
    assert!(
        reason.starts_with("semaprax.") && reason.contains('/'),
        "{cut}"
    );
    assert_eq!(entry(&source, "long")["filtered_cases"], 64);
    let sum = entry(&source, "sum");
    assert_eq!(sum["runtime_reasons"][0], "arithmetic_overflow", "{sum}");
    assert_eq!(sum["signature"]["params"][0]["type"], "borrow Vec<i64>");
    let repeat = entry(&source, "repeat");
    assert_eq!(repeat["runtime_reasons"][0], "case_limit", "{repeat}");
    assert!(
        repeat["discharged_cases"].as_u64().unwrap() > 20,
        "{repeat}"
    );
    let outer = entry(&source, "outer");
    assert_eq!(outer["runtime_reasons"][0], "callee_requires_violated");
    assert_eq!(outer["filtered_cases"], 0, "{outer}");
}

#[test]
fn a_scalar_function_may_use_text_and_lists_inside() {
    let source = module(FUNCTIONS).replace(
        "fn main() -> i64\n{\n    0\n}",
        "fn main() -> i64\n    ensures result != 1\n{\n    bytes(str\"x\")\n}",
    );
    let main = entry(&source, "main");
    assert_eq!(main["outcome"], "analyzed", "{main}");
    assert_eq!(main["counterexample"]["result"], "1", "{main}");
    let source = module(
        "@id(\"t.count\")\nfn count(n: i64) -> i64\n{\n    let items: Vec<i64> = [n, 2];\n    let mut total = 0;\n    for i in 0usize..items.len() { total += items[i] / 2; }\n    total\n}\n",
    );
    assert_eq!(entry(&source, "count")["discharged_cases"], 64);
}

/// Reports over scalar signatures keep their bytes from before text and lists.
#[test]
fn scalar_reports_keep_their_bytes() {
    let source = SCALARS;
    let text = report(
        source,
        &PropertyTestOptions {
            seed: 7,
            ..Default::default()
        },
    );
    let stable = &text[text.find("\"seed\"").unwrap()..];
    assert_eq!(
        format!(
            "{:x}",
            semaprax::digest_hex::LowerHex(Sha256::digest(stable.as_bytes()))
        ),
        "0fa816b28866e29fbb895a0ae6cf7d570977bb6bcfe08447edfa992fedf8e6e1",
        "{stable}"
    );
}
