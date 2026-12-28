//! `Option<string>` and `Result` instances carrying `string`, on every engine.
//! See `docs/OWNED-PRELUDE-STRINGS-V1.md`.

use super::owned_string_loops_v1::support::Fixture;
use crate::backend_tools::command_available;
use semaprax::interpreter::{self, InterpreterOptions};
use semaprax::wasm::internal_strings::{emit_text_toolkit_module, InternalStringOptions};
use semaprax::{format, graph, hir, parse, verify, wasm};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

const SOURCE: &str = r#"module test.owned_prelude_strings;

@id("text.parse")
fn parse_positive(value: i64) -> Result<i64, string>
{
    if value > 0 { Ok(value) } else { Err(string_concat("bad ", string_from_i64(value))) }
}

@id("text.find")
fn find(value: i64) -> Option<string>
{
    if value > 0 { Some(string_from_i64(value)) } else { None }
}

@id("text.peek")
fn peek(value: borrow Result<i64, string>) -> i64
{
    match borrow value { Ok(number) => number, Err(message) => string_len(message), }
}

@id("text.add")
fn add(value: own Result<i64, string>, extra: i64) -> i64
{
    match own value { Ok(number) => number + extra, Err(message) => string_len(message) + extra, }
}

@id("text.describe")
fn describe(value: i64) -> string
{
    match own parse_positive(value) { Ok(number) => string_from_i64(number), Err(message) => message, }
}

@id("text.wrap")
fn wrap(value: i64) -> Result<bool, string>
{
    match own parse_positive(value) {
        Ok(number) => Ok(number > 3),
        Err(message) => Err(string_concat("wrap: ", message)),
    }
}

@id("text.required")
fn required(value: i64) -> Result<string, string>
{
    match own find(value) { Some(text) => Ok(text), None => Err("absent"), }
}

@id("text.next")
fn next(value: i64) -> Result<i64, string>
    ensures value != -40
{
    let first = parse_positive(value)?;
    let second = parse_positive(first - 2)?;
    Ok(first + second)
}

@id("text.sized")
fn sized(value: i64) -> Result<usize, string>
{
    let text = required(value)?;
    Ok(usize_from_i64(string_len(text)))
}

@id("text.coded")
fn coded(value: i64) -> Result<string, u8>
{
    if value > 0 { Ok("coded") } else { Err(9u8) }
}

@id("text.relay")
fn relay(value: i64) -> Result<string, u8>
{
    let text = coded(value)?;
    Ok(string_concat(text, "!"))
}

@id("text.read")
fn read(text: string) -> Result<i64, string>
{
    if let Some(n) = string_to_i64(text) { Ok(n) } else { Err("bad") }
}

@id("text.grade")
fn grade(value: i64) -> Result<i64, string>
{
    match value {
        0 => Err("zero"),
        n if n < 0 => { let size = 0 - n; Err(string_concat("minus ", string_from_i64(size))) },
        n => Ok(n * 2),
    }
}

@id("text.label")
fn label(value: Option<i64>) -> Option<string>
{
    match value { Some(n) if n > 9 => Some(string_from_i64(n)), Some(n) => Some("small"), None => None, }
}

@id("text.split")
fn split(value: i64) -> Result<i64, string>
{
    match value { 0 => Err(string_concat("no ", string_from_i64(1 / value))), n => Ok(10 / (n - 5)), }
}

@id("text.half")
fn half(value: i64) -> Option<i64>
{
    if value % 2 == 0 { Some(value / 2) } else { None }
}

@id("text.nested")
fn nested(text: string) -> string
{
    match read(text) {
        Ok(n) => match half(n) { Some(h) => string_concat("half is ", string_from_i64(h)), None => "odd", },
        Err(message) => message,
    }
}

@id("text.ranked")
fn ranked(value: i64) -> string
{
    match half(value) {
        Some(h) => match h { 21 => "half", _ => match half(h) { Some(k) => string_from_i64(1 / k), None => "other", }, },
        None => string_from_i64(value),
    }
}

@id("case.nested")
fn nested_arms() -> i64
{
    let kept = match half(8) { Some(h) => match half(h) { Some(k) => "even", None => "odd", }, None => string_from_i64(8), };
    string_len(nested("42")) + string_len(nested("7")) * 10 + string_len(nested("x")) * 100 + string_len(ranked(42)) * 1000 + string_len(ranked(8)) * 10000 + string_len(ranked(6)) * 100000 + string_len(ranked(7)) * 1000000 + string_len(kept) * 10000000
}

@id("text.guarded")
fn guarded(value: i64) -> string
{
    match half(value) {
        Some(h) if h > 3 => match half(h) { Some(k) => "half", None => "odd", },
        Some(h) => "y",
        None => "x",
    }
}

@id("case.nested-guard")
fn nested_guarded_arms() -> i64
{
    string_len(guarded(8)) * 100 + string_len(guarded(10)) * 10 + string_len(guarded(2))
}

@id("text.size")
fn size(text: string) -> i64
{
    string_len(text)
}

@id("text.bound")
fn bound(value: i64) -> string
{
    let text = match parse_positive(value) { Ok(number) => "fine", Err(message) => message, };
    text
}

@id("text.passed")
fn passed(value: i64) -> i64
{
    size(match parse_positive(value) { Ok(number) => string_from_i64(number * 100), Err(message) => message, })
}

@id("case.match-consumers")
fn match_consumers() -> i64
{
    string_len(bound(3)) + string_len(bound(-3)) * 10 + passed(7) * 100 + passed(-12) * 1000
}

@id("case.nested-fail")
fn fail_in_nested_arm() -> i64
{
    let held = find(1);
    string_len(ranked(0))
}

@id("case.arms")
fn built_in_arms() -> i64
{
    let big: Option<i64> = Some(123);
    let small: Option<i64> = Some(5);
    let none: Option<i64> = None;
    let a = match own read("41") { Ok(n) => n, Err(message) => 0 - string_len(message), };
    let b = match own read("x") { Ok(n) => n, Err(message) => 0 - string_len(message), };
    let c = match own grade(-12) { Ok(n) => n, Err(message) => string_len(message), };
    let d = match own grade(0) { Ok(n) => n, Err(message) => string_len(message), };
    let e = match own grade(21) { Ok(n) => n, Err(message) => string_len(message), };
    let f = match own label(big) { Some(text) => string_len(text), None => 7, };
    let g = match own label(small) { Some(text) => string_len(text), None => 7, };
    let h = match own label(none) { Some(text) => string_len(text), None => 7, };
    a + b + c + d + e + f + g + h
}

@id("case.arms-fail")
fn fail_in_built_arm() -> i64
{
    let held = find(1);
    match own split(5) { Ok(n) => n, Err(message) => string_len(message), }
}

@id("case.bind")
fn bind() -> i64
{
    let known: Option<string> = Some("text");
    let empty: Option<string> = None;
    let first = match own known { Some(text) => string_len(text), None => 0, };
    first * 10 + match own empty { Some(text) => string_len(text), None => 7, }
}

@id("case.borrow")
fn borrow_then_move() -> i64
{
    let failed = parse_positive(0);
    peek(failed) + peek(failed) * 10 + add(failed, 100)
}

@id("case.drop")
fn drop_unused() -> i64
{
    let failed = parse_positive(-1);
    let present = parse_positive(5);
    let text = find(12);
    let empty = find(0);
    match own parse_positive(-22) { Ok(number) => number, Err(message) => 3, }
}

@id("case.move")
fn move_out() -> i64
{
    string_len(describe(-3)) * 10 + string_len(describe(1234))
}

@id("case.convert")
fn convert() -> i64
{
    let left = match own wrap(-1) { Ok(flag) => 0, Err(message) => string_len(message), };
    let right = match own wrap(4) { Ok(flag) => if flag { 100 } else { 0 }, Err(message) => 0, };
    let some = match own required(77) { Ok(text) => string_len(text), Err(message) => 0, };
    let none = match own required(0) { Ok(text) => 0, Err(message) => string_len(message), };
    left + right + some * 1000 + none * 10000
}

@id("case.try")
fn propagate() -> i64
{
    add(next(9), 0) * 10000 + add(next(1), 0) * 100 + add(next(0), 0)
}

@id("case.try-changed")
fn propagate_changed() -> i64
{
    let found = match own sized(123) { Ok(size) => i64_from_usize(size), Err(message) => 0, };
    let absent = match own sized(0) { Ok(size) => 0, Err(message) => string_len(message), };
    let kept = match own relay(1) { Ok(text) => string_len(text), Err(code) => 0, };
    let code = match own relay(0) { Ok(text) => 0, Err(code) => i64_from_u8(code), };
    found * 1000 + absent * 100 + kept * 10 + code
}

@id("case.fail-arm")
fn fail_in_arm() -> i64
{
    let held = find(1);
    match own parse_positive(0) { Ok(number) => number, Err(message) => 1 / (string_len(message) - 5), }
}

@id("case.fail-argument")
fn fail_in_argument() -> i64
{
    let zero = 0;
    let held = parse_positive(-5);
    add(held, 1 / zero)
}

@id("case.fail-ensures")
fn fail_in_postcondition() -> i64
{
    add(next(-40), 0)
}

@id("app.main")
fn main() -> i64
{
    bind() + borrow_then_move() + drop_unused() + move_out() + convert() + propagate() + propagate_changed()
}
"#;

/// Every case and its one observation on every engine.
const CASES: &[(&str, &str)] = &[
    ("case.bind", "ok|47"),
    ("case.borrow", "ok|160"),
    ("case.drop", "ok|3"),
    ("case.move", "ok|64"),
    ("case.convert", "ok|62112"),
    ("case.try", "ok|160605"),
    ("case.try-changed", "ok|3669"),
    ("case.fail-arm", "semaprax.arithmetic.v1|4"),
    ("case.fail-argument", "semaprax.arithmetic.v1|4"),
    ("case.fail-ensures", "semaprax.contract.v1|2"),
    // Issue #3018: owned values built in the arms of a by-value `match`.
    ("case.arms", "ok|107"),
    ("case.arms-fail", "semaprax.arithmetic.v1|4"),
    // Issue #3019: a `match` that is the value of a variant arm hands its
    // `string` to the enclosing `match`.
    ("case.nested", "ok|41514340"),
    ("case.nested-guard", "ok|431"),
    ("case.nested-fail", "semaprax.arithmetic.v1|4"),
    // An owning `match` hands its `string` to a binding and to a call argument.
    ("case.match-consumers", "ok|7364"),
    ("app.main", "ok|226660"),
];

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("owned-prelude-strings.spx")).unwrap()
}

#[test]
fn owned_prelude_strings_round_trip_in_source_and_graph() {
    let short = program(SOURCE);
    let errors = verify::verify(&short);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&short);
    for explicit in [
        "Result<i64, string>::Err { error: string_concat(\"bad \", string_from_i64(value)) }",
        "Option<string>::None {}",
        "let known: Option<string> = Option<string>::Some { value: \"text\" };",
        "Result::Err { error: message } => message",
        // Issue #3018: the arms select a number and a plain `if` builds the value.
        "Option::Some { value: n } => 0, _ => 1, };",
        "Result<i64, string>::Ok { value: match ",
        "Result<i64, string>::Err { error: \"bad\" }",
        "0 => 0, n if n < 0 => 1, n => 2, };",
        "n => { let size = 0 - n; string_concat(\"minus \", string_from_i64(size)) }, }",
        "Option<string>::None {} }",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    let json = graph::to_json(&short).unwrap();
    assert_eq!(json, graph::to_json(&explicit).unwrap());
    assert!(json.contains("core.string.drop"));
    hir::validate(&hir::resolve(&short).unwrap()).unwrap();
}

#[test]
fn owned_prelude_strings_run_on_the_interpreter() {
    interpreted(SOURCE, CASES);
}

pub(super) fn interpreted(source: &str, cases: &[(&str, &str)]) {
    let fixture = Fixture::new(&format::canonical(&program(source)));
    for (id, expected) in cases {
        let result = interpreter::internal_strings::interpret(
            &fixture.source,
            id,
            &[],
            &InterpreterOptions::default(),
        )
        .unwrap_or_else(|error| panic!("{id}: {error:?}"));
        let envelope: Value = serde_json::from_str(&result.envelope).unwrap();
        let outcome = &envelope["payload"]["outcome"];
        let observed = if outcome["kind"] == "returned" {
            format!("ok|{}", outcome["value"].as_str().unwrap())
        } else {
            format!(
                "{}|{}",
                outcome["status"]["domain_id"].as_str().unwrap(),
                outcome["status"]["code"].as_u64().unwrap()
            )
        };
        assert_eq!(&observed, expected, "{id}");
    }
    fixture.cleanup();
}

/// The probe's allocator aborts on a second or foreign free, and every call
/// must leave no allocation behind, whether it returned or failed.
#[test]
fn native_c_frees_every_prelude_string_exactly_once() {
    settled_native(SOURCE, CASES);
}

pub(super) fn settled_native(source: &str, cases: &[(&str, &str)]) {
    if !command_available("clang") {
        return;
    }
    let generated = semaprax::codegen::emit_c(&program(source)).unwrap();
    let mut probe = format!(
        "{}\n{}\n{generated}\n#undef malloc\n#undef free\nint main(void) {{\nREQUIRE(fixture_binary_stdout());\nstruct spx_status_entry entries[32]; struct spx_context context={{0}}; REQUIRE(spx_context_init(&context,19,entries,32,NULL,NULL,NULL));\n",
        include_str!("../support/native_fixture_stdio.c"),
        include_str!("../native_owned_utf8_settlement_v1/allocations.c")
    );
    let mut expected = String::new();
    for (id, observation) in cases {
        let symbol = crate::native_names::declaration(id);
        probe.push_str(&format!(
            r#"{{
    size_t before=fixture_allocations;
    int64_t value=INT64_MIN;
    spx_status_token token={symbol}(&context,&value);
    if(token==0) {{ (void)printf("{id}|ok|%lld\n",(long long)value); }}
    else {{
        REQUIRE(value==INT64_MIN);
        const struct spx_normalized_status *status=spx_status_resolve(&context,token);
        REQUIRE(status!=NULL);
        (void)printf("{id}|%s|%u\n",status->domain_id,(unsigned)status->code);
    }}
    REQUIRE(fixture_allocations>before);
    REQUIRE(fixture_live==0 && fixture_allocations==fixture_frees);
}}
"#
        ));
        expected.push_str(&format!("{id}|{observation}\n"));
    }
    probe.push_str("return 0; }\n");
    let mut fixture = Fixture::new(source);
    for optimization in ["-O0", "-O2"] {
        assert_eq!(fixture.native(&probe, optimization), expected);
    }
    fixture.cleanup();
}

/// The standalone runtime settles its arena after every call: a leaked or
/// twice-released owner poisons the instance and the next call throws.
#[test]
fn wasm_text_toolkit_settles_every_prelude_string() {
    settled_toolkit(SOURCE, CASES);
}

pub(super) fn settled_toolkit(source: &str, cases: &[(&str, &str)]) {
    if !command_available("node") {
        return;
    }
    let ids = cases
        .iter()
        .map(|(id, _)| (*id).to_owned())
        .collect::<Vec<_>>();
    let artifact =
        emit_text_toolkit_module(&program(source), &ids, InternalStringOptions::default()).unwrap();
    let mut fixture = Fixture::new(source);
    fixture.write("program.wasm", artifact.wasm_bytes());
    fixture.write("program.mjs", artifact.runtime_source());
    let script = fixture.write(
        "probe.mjs",
        format!(
            r#"import {{readFileSync}} from 'node:fs';
import {{instantiate}} from './program.mjs';
const api=await instantiate(Uint8Array.from(readFileSync('program.wasm')));
for(const id of {}){{
  let first;
  for(let repeat=0;repeat<3;repeat++){{
    const outcome=api.call(id);
    const observed=outcome.kind==='success'?`ok|${{outcome.value}}`:`${{outcome.domain}}|${{outcome.code}}`;
    if(first===undefined)first=observed;else if(first!==observed)throw new Error(id);
  }}
  process.stdout.write(`${{id}}|${{first}}\n`);
}}
"#,
            serde_json::to_string(&ids).unwrap()
        ),
    );
    let output = Command::new("node")
        .current_dir(&fixture.root)
        .arg(script)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected = cases
        .iter()
        .map(|(id, observation)| format!("{id}|{observation}\n"))
        .collect::<String>();
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    fixture.cleanup();
}

/// Run `main` of the default web package 32 times. The host ledger must be
/// empty after every run, and every run must agree.
pub(super) fn settled_web_main(program: &semaprax::ast::Program) -> String {
    let directory = crate::temp_dir::TempDir::new("owned-prelude-strings-web");
    let root = directory.join("web");
    wasm::build_web(program, &root).unwrap();
    let runtime = std::fs::read_to_string(root.join("semaprax.js")).unwrap();
    let mut observed = runtime.clone();
    for (statement, count) in [
        ("entries.set(token, owned);", "globalThis.live++;"),
        ("entries.delete(decoded.token);", "globalThis.live--;"),
    ] {
        assert_eq!(runtime.matches(statement).count(), 1);
        observed = observed.replace(statement, &format!("{statement} {count}"));
    }
    // A package can keep a string in module memory instead of the host table.
    // Count those entries independently, as scripts/shape_parity/probe.py does.
    let texts = "const texts = createTextMemory();";
    if runtime.contains(texts) {
        assert_eq!(runtime.matches(texts).count(), 1);
        observed = observed.replace(texts, &format!("{texts} globalThis.textOwners = texts;"));
    }
    std::fs::write(root.join("observed.mjs"), observed).unwrap();
    std::fs::write(
        root.join("probe.mjs"),
        r#"import {readFile} from 'node:fs/promises';
import {instantiateBytes,semanticStatus} from './observed.mjs';
globalThis.live=0;
const {instance}=await instantiateBytes(await readFile('./app.wasm'),{maxOwnedByteEntries:16});
let first;
for(let repeat=0;repeat<32;repeat++){
  let observed;
  try{observed=`ok|${instance.exports.semaprax_main()}`}
  catch(error){const status=semanticStatus(error);if(status===null)throw error;observed=`${status.domain_id}|${status.code}`}
  if(globalThis.live!==0)throw Error(`live owners ${globalThis.live}`);
  const texts=globalThis.textOwners?.entries()??0;
  if(texts!==0)throw Error(`live texts ${texts}`);
  if(first===undefined)first=observed;else if(first!==observed)throw Error(observed);
}
process.stdout.write(first);
"#,
    )
    .unwrap();
    let output = Command::new("node")
        .arg("probe.mjs")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// The default Web package takes the aggregate lowering. Its host ledger must
/// be empty after every entry, including the failing ones.
#[test]
fn default_web_package_settles_every_prelude_string() {
    if !command_available("node") {
        return;
    }
    for (main, expected) in [
        ("fail_in_arm()", "semaprax.arithmetic.v1|4"),
        ("fail_in_argument()", "semaprax.arithmetic.v1|4"),
        ("fail_in_postcondition()", "semaprax.contract.v1|2"),
        ("fail_in_nested_arm()", "semaprax.arithmetic.v1|4"),
        ("nested_arms() + nested_guarded_arms()", "ok|41514771"),
        ("match_consumers()", "ok|7364"),
        ("bind() + borrow_then_move() + drop_unused() + move_out() + convert() + propagate() + propagate_changed()", "ok|226660"),
    ] {
        let (head, _) = SOURCE.split_once("@id(\"app.main\")").unwrap();
        let source = format!("{head}@id(\"app.main\")\nfn main() -> i64 {{ {main} }}\n");
        assert_eq!(settled_web_main(&program(&source)), expected, "{main}");
    }
}

/// All eight Copy scalars on either side of the `string`, constructed,
/// returned, matched and propagated.
#[test]
fn every_copy_scalar_pairs_with_an_owned_string() {
    for (ty, value) in [
        ("i64", "7"),
        ("i32", "7i32"),
        ("u8", "7u8"),
        ("usize", "7usize"),
        ("char", "'x'"),
        ("f32", "1.5f32"),
        ("f64", "1.5"),
        ("bool", "true"),
    ] {
        let source = format!(
            r#"module test.owned_prelude_scalars;
@id("s.left") fn left(ok: bool) -> Result<{ty}, string> {{ if ok {{ Ok({value}) }} else {{ Err("left") }} }}
@id("s.right") fn right(ok: bool) -> Result<string, {ty}> {{ if ok {{ Ok("rightx") }} else {{ Err({value}) }} }}
@id("s.take") fn take(ok: bool) -> {ty} {{ match own left(ok) {{ Ok(v) => v, Err(e) => {value}, }} }}
@id("s.kept") fn kept(ok: bool) -> Result<string, {ty}> {{ let text = right(ok)?; Ok(string_concat(text, "!")) }}
@id("s.same") fn same(ok: bool) -> Result<bool, string> {{ let v = left(ok)?; Ok(v == {value}) }}
@id("app.main") fn main() -> i64 {{
    let a = match own left(false) {{ Ok(v) => 0, Err(e) => string_len(e), }};
    let b = match own kept(true) {{ Ok(s) => string_len(s), Err(v) => 0, }};
    let c = match own kept(false) {{ Ok(s) => 0, Err(v) => if v == {value} {{ 1 }} else {{ 0 }}, }};
    let d = match own same(true) {{ Ok(flag) => if flag {{ 1 }} else {{ 0 }}, Err(e) => 0, }};
    let e = match own same(false) {{ Ok(flag) => 0, Err(e) => string_len(e), }};
    let f = if take(true) == take(false) {{ 1 }} else {{ 0 }};
    a * 100000 + b * 10000 + c * 1000 + d * 100 + e * 10 + f
}}
"#
        );
        let interpreted = crate::probes::run_cli(&source, "owned-prelude-scalars", false);
        assert_eq!(
            String::from_utf8_lossy(&interpreted.stdout).trim(),
            "471141",
            "{ty}: {}",
            String::from_utf8_lossy(&interpreted.stderr)
        );
        let checked = program(&source);
        if command_available("clang") {
            let native = crate::probes::run_native(&checked);
            assert_eq!(
                String::from_utf8_lossy(&native.stdout).trim(),
                "471141",
                "{ty}"
            );
        }
        if command_available("node") {
            let web = crate::probes::verify_web(&checked, &["471141"]);
            assert!(
                web.status.success(),
                "{ty}: {}",
                String::from_utf8_lossy(&web.stderr)
            );
        }
    }
}

#[test]
fn shapes_outside_the_profile_stay_refused() {
    let helper = "@id(\"t.make\") fn make(n: i64) -> Result<i64, string> { if n > 0 { Ok(n) } else { Err(\"bad\") } }";
    for (declarations, body, code) in [
        ("@id(\"r\") fn r() -> Option<Option<string>> { Option<Option<string>>::None {} }", "0", "SPX-T223"),
        ("@id(\"r\") fn r() -> Result<Option<i64>, string> { Err(\"x\") }", "0", "SPX-T223"),
        ("@id(\"p\") record Q { @id(\"p.x\") x: i64, } @id(\"q\") record P { @id(\"q.x\") x: Q, } @id(\"r\") fn r() -> Result<P, string> { Err(\"x\") }", "0", "SPX-T223"),
        ("@id(\"r\") fn r<T>(v: own Result<T, string>) -> Result<T, string> { v }", "0", "SPX-T224"),
        ("@id(\"r\") fn r() -> Result<Bytes, string> { Err(\"x\") }", "0", "SPX-T268"),
        ("@id(\"p\") record P { @id(\"p.x\") x: Option<string>, @id(\"p.y\") y: [u8; 2], }", "0", "SPX-T223"),
        // A class without a parent is read as a record (`class_members`).
        ("@id(\"a\") class A { @id(\"a.n\") n: i64, } @id(\"p\") class P : A { @id(\"p.x\") x: Option<string>, }", "0", "SPX-T234"),
        ("@id(\"p\") variant P { @id(\"p.a\") A { @id(\"p.a.x\") x: Option<string>, }, }", "0", "SPX-T215"),
        ("", "let v = vec_with_capacity<Option<string>>(1usize); 0", "SPX-T281"),
        ("", "match own make(0) { Ok(v) => v, _ => 0, }", "SPX-O117"),
        ("", "let r = make(0); let a = match own r { Ok(v) => v, Err(e) => 0, }; a + match own r { Ok(v) => v, Err(e) => 0, }", "SPX-O101"),
        ("", "let mut r = make(0); r = make(1); 0", "SPX-U105"),
        // A value of before the loop would be consumed on the first iteration.
        ("", "let mut n = 0; let r = make(0); while n < 2 { n = n + 1 + match own r { Ok(v) => v, Err(e) => 1, }; 0 } n", "SPX-T252"),
        ("@id(\"r\") fn r(v: borrow Result<i64, string>) -> string { match borrow v { Ok(n) => \"ok\", Err(e) => e, } }", "0", "SPX-T216"),
        ("@id(\"r\") fn r(n: i64) -> Result<i64, i64> { let v = make(n)?; Ok(v) }", "0", "SPX-T219"),
        ("@id(\"r\") fn r(n: i64) -> Result<i64, string> { let held = \"x\"; let v = make(n)?; Ok(v + string_len(held)) }", "0", "SPX-T218"),
        ("@id(\"o\") fn o() -> Option<string> { None } @id(\"r\") fn r() -> Option<string> { let t = o()?; Some(t) }", "0", "SPX-T218"),
    ] {
        let source = format!(
            "module t; {helper} {declarations} @id(\"app.main\") fn main() -> i64 {{ {body} }}"
        );
        let parsed = program(&source);
        let errors = verify::verify(&parsed);
        assert!(
            errors.iter().any(|error| error.code == code),
            "{code}: {source}\n{errors:?}"
        );
        assert!(hir::resolve(&parsed).is_err(), "{source}");
    }
}

/// Issues #3003 and #3018: an arm may end in a plain `if` whose branches make
/// the declared type. A by-value match without a `string` is left as written.
#[test]
fn an_owned_value_from_another_arm_shape_names_the_plain_if() {
    let nested = "module t; @id(\"t.parse\") fn parse(text: string) -> Result<i64, string> { if let Some(n) = string_to_i64(text) { if n > 0 { Ok(n) } else { Err(\"low\") } } else { Err(\"bad\") } } @id(\"app.main\") fn main() -> i64 { 0 }";
    let errors = verify::verify(&program(nested));
    assert!(errors.is_empty(), "{errors:?}");
    let copy = program("module t; @id(\"t.half\") fn half(n: i64) -> Result<i64, i64> { match n % 2 { 0 => Ok(n / 2), _ => Err(n), } } @id(\"app.main\") fn main() -> i64 { 0 }");
    assert!(verify::verify(&copy).is_empty());
    let canonical = format::canonical(&copy);
    assert!(
        canonical.contains("match n % 2 { 0 => Result<i64, i64>::Ok"),
        "{canonical}"
    );
    assert!(!canonical.contains("_if"), "{canonical}");
}

/// A payload `match` lists the other arms' cases, so a variant with one case
/// gets no unreachable catch-all (`SPX-M102`).
#[test]
fn a_single_case_scrutinee_builds_an_owned_value_in_its_arms() {
    let source = "module t; @id(\"t.wrap\") variant Wrap { @id(\"t.wrap.only\") Only { @id(\"t.wrap.only.n\") n: i64 }, } @id(\"t.f\") fn f(w: Wrap) -> Result<i64, string> { match w { Wrap::Only { n } if n > 3 => Ok(n + 1), Wrap::Only { n } => Err(string_from_i64(n)), } } @id(\"app.main\") fn main() -> i64 { match own f(Wrap::Only { n: 4 }) { Ok(v) => v, Err(e) => 0 - 1, } }";
    let parsed = program(source);
    let errors = verify::verify(&parsed);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&parsed);
    assert!(
        canonical.contains("value: match w { Wrap::Only { n } => n + 1, } }"),
        "{canonical}"
    );
    assert_eq!(format::canonical(&program(&canonical)), canonical);
    hir::resolve(&parsed).unwrap();
}

/// A refused text payload names the shapes that work.
#[test]
fn refused_text_payloads_name_an_alternative() {
    let source = "module t; @id(\"r\") fn r() -> Result<Option<i64>, string> { Err(\"x\") } @id(\"app.main\") fn main() -> i64 { 0 }";
    let errors = verify::verify(&program(source));
    let refusal = errors
        .iter()
        .find(|error| error.code == "SPX-T223")
        .unwrap();
    let help = refusal.help.as_deref().unwrap();
    assert!(help.contains("`Option<string>`"), "{help}");
    assert!(help.contains("declare a variant"), "{help}");
}

/// `?` on a `Result` of Copy scalars inside a function whose result carries a
/// `string` has no lowering; the refusal names the arms to write.
#[test]
fn a_try_into_an_owned_result_names_the_arms() {
    let source = |body: &str| {
        format!(
            "module test.try_shape;\n\n@id(\"t.parse\")\nfn parse(n: i64) -> Result<i64, i64>\n{{\n    if n > 3 {{ Ok(n - 3) }} else {{ Err(n) }}\n}}\n\n@id(\"t.subject\")\nfn subject(n: i64) -> Result<string, i64>\n{{\n{body}\n}}\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n    match subject(8) {{ Ok(v) => string_len(v), Err(e) => 0 - e, }}\n}}\n"
        )
    };
    let refused = program(&source(
        "    let q = if n > 4 { parse(n)? } else { 3 };\n    Ok(string_from_i64(q))",
    ));
    let errors = hir::resolve(&refused).unwrap_err();
    let refusal = errors
        .iter()
        .find(|error| error.code == "SPX-H006")
        .unwrap_or_else(|| panic!("{errors:?}"));
    let help = refusal.help.as_deref().unwrap();
    assert!(
        help.contains("`match f(n) { Ok(v) => Ok(string_from_i64(v)), Err(e) => Err(e), }`"),
        "{help}"
    );
    let written = program(&source(
        "    match parse(n) { Ok(v) => Ok(string_from_i64(v)), Err(e) => Err(e), }",
    ));
    let errors = verify::verify(&written);
    assert!(errors.is_empty(), "{errors:?}");
    hir::validate(&hir::resolve(&written).unwrap()).unwrap();
}

const BUILT: &str = r#"module test.built_variants;

@id("b.msg")
variant Msg { @id("b.text") Text { @id("b.body") body: string, }, @id("b.empty") Empty {}, }

@id("b.peek")
fn peek(value: borrow Result<i64, string>) -> i64
{
    match borrow value { Ok(number) => number, Err(message) => string_len(message), }
}

@id("b.literal")
fn literal() -> i64
{
    let o: Result<i64, string> = Err("abc");
    match borrow o { Ok(k) => k, Err(e) => string_len(e), }
}

@id("b.joined")
fn joined() -> i64
{
    let o: Option<string> = Some(string_concat("ab", "c"));
    match borrow o { Some(e) => string_len(e), None => 0, }
}

@id("b.own_variant")
fn own_variant() -> i64
{
    let o = Msg::Text { body: "abc" };
    match borrow o { Msg::Text { body } => string_len(body), Msg::Empty {} => 0, }
}

@id("b.chosen")
fn chosen(c: bool) -> i64
{
    let o: Option<string> = if c { Some("abc") } else { None };
    match borrow o { Some(e) => string_len(e), None => 0, }
}

@id("b.lent")
fn lent() -> i64
{
    let o: Result<i64, string> = Err("abc");
    peek(o)
}

@id("b.compared")
fn compared() -> i64
{
    let o: Result<i64, string> = Err("abc");
    match borrow o { Ok(k) => k, Err(e) => if e == "abc" { 1 } else { 2 }, }
}

@id("b.twice")
fn twice() -> i64
{
    let o: Option<string> = Some(string_concat("ab", "c"));
    let first = match borrow o { Some(e) => string_len(e), None => 0, };
    first + match own o { Some(e) => string_len(e), None => 0, }
}

@id("app.main")
fn main() -> i64
{
    literal() + joined() + own_variant() + chosen(true) + chosen(false) + lent() + compared() + twice()
}
"#;

/// A variant with a text payload that is built in the function and then
/// borrowed. The native borrowing match read the payload from the inline
/// field of the variant, which only a call result fills; a constructor keeps
/// the text in its plan slot, so every function here read a null text and the
/// program stopped with SIGSEGV. The tests above cover call results only.
#[test]
fn a_built_variant_lends_its_text_payload_on_every_engine() {
    let interpreted = crate::probes::run_cli(BUILT, "built-variants", false);
    assert_eq!(
        String::from_utf8_lossy(&interpreted.stdout).trim(),
        "22",
        "{}",
        String::from_utf8_lossy(&interpreted.stderr)
    );
    let checked = program(BUILT);
    if command_available("clang") {
        let native = crate::probes::run_native(&checked);
        assert!(native.status.success(), "{native:?}");
        assert_eq!(String::from_utf8_lossy(&native.stdout).trim(), "22");
    }
    if command_available("node") {
        let web = crate::probes::verify_web(&checked, &["22"]);
        assert!(
            web.status.success(),
            "{}",
            String::from_utf8_lossy(&web.stderr)
        );
    }
}

const LOOP_OUTCOMES: &str = r#"module test.loop_outcomes;

@id("o.find")
fn find(i: i64) -> Option<string>
{
    if i % 2 == 0 { Some(string_concat("n", string_from_i64(i))) } else { None }
}

@id("o.parse")
fn parse(i: i64) -> Result<i64, string>
{
    if i < 3 { Ok(i * 2) } else { Err(string_concat("bad ", string_from_i64(i))) }
}

@id("o.calls")
fn calls() -> i64
{
    let mut total = 0;
    for i in 0..5 {
        match find(i) {
            Some(text) => { total += string_len(text); },
            None => { total += 100; },
        }
        let got = match parse(i) {
            Ok(n) => n,
            Err(message) => string_len(message) * 1000,
        };
        total += got;
    }
    total
}

@id("o.named")
fn named() -> i64
{
    let mut total = 0;
    let mut i = 0;
    while i < 6 {
        i += 1;
        let found = find(i);
        let unused = parse(i);
        if i == 3 { continue; }
        let size = match borrow found {
            Some(text) => string_len(text),
            None => 7,
        };
        if i == 5 { break; }
        total += size;
    }
    total
}

@id("o.built")
fn built() -> i64
{
    let mut total = 0;
    for i in 0..3 {
        let made: Option<string> = Some(string_from_i64(i * 100));
        let failed: Result<i64, string> = Err("no");
        total += match made {
            Some(text) => string_len(text),
            None => 0,
        };
        total += match failed {
            Ok(n) => n,
            Err(message) => string_len(message) * 10,
        };
    }
    total
}

@id("o.stops")
fn stops() -> i64
{
    let mut total = 0;
    for i in 0..6 {
        let found = find(i + 1);
        match borrow found {
            Some(text) => {
                if i == 3 { break; }
                total += string_len(text);
            },
            None => { continue; },
        }
        total += 1;
    }
    total
}

@id("o.leaves")
fn leaves(limit: i64) -> i64
{
    let mut total = 0;
    for i in 0..limit {
        match parse(i) {
            Ok(n) => { total += n; },
            Err(message) => { return string_len(message) * 10; },
        }
    }
    total
}

@id("app.main")
fn main() -> i64
{
    calls() + named() * 100000 + built() * 10000000 + stops() * 1000000000 + leaves(5) * 10000000000 + leaves(2) * 1000000000000
}
"#;

/// A loop body may build an `Option<string>` or a `Result<T, string>`, take
/// one from a call, name it and match it, by value and with `match borrow`.
/// The value belongs to the iteration: an arm that takes the text releases it
/// at its end, and the end of the body, `continue`, `break` and `return`
/// release what is left. Until now each of these was `SPX-T252` and the body
/// had to move into a helper function.
#[test]
fn a_loop_body_holds_a_text_outcome_on_every_engine() {
    // calls 10212, named 11, built 67, stops 3, leaves 50 and 2.
    let value = "2503671110212";
    let interpreted = crate::probes::run_cli(LOOP_OUTCOMES, "loop-outcomes", false);
    assert_eq!(
        String::from_utf8_lossy(&interpreted.stdout).trim(),
        value,
        "{}",
        String::from_utf8_lossy(&interpreted.stderr)
    );
    let checked = program(LOOP_OUTCOMES);
    if command_available("clang") {
        let native = crate::probes::run_native(&checked);
        assert!(native.status.success(), "{native:?}");
        assert_eq!(String::from_utf8_lossy(&native.stdout).trim(), value);
    }
    if command_available("node") {
        let web = crate::probes::verify_web(&checked, &[value]);
        assert!(
            web.status.success(),
            "{}",
            String::from_utf8_lossy(&web.stderr)
        );
    }
}

/// An arm of `match borrow` leaves the iteration that owns the value: the exit
/// finalizes the owner while the arm still reads it.
#[test]
fn a_borrowed_arm_leaves_the_iteration_that_owns_the_value() {
    let source = r#"module test.borrowed_exit;

@id("o.find")
fn find(i: i64) -> Option<string>
{
    if i % 2 == 0 { Some(string_from_i64(i)) } else { None }
}

@id("o.stops")
fn stops() -> i64
{
    let mut n = 0;
    for i in 0..5 {
        let f = find(i);
        match borrow f {
            Some(t) => { if i == 4 { break; } if i == 2 { continue; } n += string_len(t); },
            None => { n += 10; },
        }
    }
    n
}

@id("o.leaves")
fn leaves() -> i64
{
    let mut n = 0;
    for i in 0..5 {
        let f = find(i);
        match borrow f {
            Some(t) => { if i == 2 { return string_len(t) + n; } n += string_len(t); },
            None => { n += 10; },
        }
    }
    0
}

@id("app.main")
fn main() -> i64
{
    stops() * 100 + leaves()
}
"#;
    for native in [false, true] {
        let output = crate::probes::run_cli(source, "borrowed-exit", native);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "2112",
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
