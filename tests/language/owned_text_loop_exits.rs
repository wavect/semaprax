//! Vectors changed beside owned text, loops that always exit, exits behind a
//! computed text, and guard chains in one scalar match (#2954).
use super::owned_string_loops_v1::support::Fixture;
use crate::backend_tools::command_available;
use semaprax::interpreter::{self, InterpreterOptions};
use semaprax::{format, graph, hir, parse, verify, wasm};
use std::path::Path;

const SOURCE: &str = r#"module test.owned_text_loop_exits;

@id("item.pair")
record Pair { @id("item.pair.x") x: i64, @id("item.pair.y") y: i64, }

@id("vector.push")
fn push() -> i64
{
    let word = "ab";
    let mut v = vec_push<i64>(vec_with_capacity<i64>(41usize), 1);
    for i in 0..40 {
        v = vec_push<i64>(v, string_len(word) + string_len(string_from_i64(i)));
    }
    let mut total = 0;
    for n in v { total += n; }
    total
}

@id("vector.element")
fn element() -> i64
{
    let word = "ab";
    let mut v: Vec<i64> = [1, 2];
    for i in 0..2 {
        v[i as usize] = if word == "ab" { string_len("xy" + string_from_i64(i)) + i } else { 0 };
    }
    v[0] * 10 + v[1]
}

@id("vector.set")
fn set() -> i64
{
    let word = "ab";
    let mut v: Vec<i64> = [5];
    let mut i = 0;
    while i < 3 {
        v = vec_set<i64>(v, 0usize, i + string_len(word));
        i = i + 1;
        0
    }
    v[0]
}

@id("vector.index-failure")
fn index_failure() -> i64
{
    let word = "ab";
    let mut v: Vec<i64> = [1, 2];
    for i in 0..3 {
        v[i as usize] = string_len(word) + string_len("c" + string_from_i64(i));
    }
    v[0]
}

@id("vector.value-failure")
fn value_failure() -> i64
{
    let word = "ab";
    let mut v: Vec<i64> = [1, 2];
    for i in 0..2 {
        v[i as usize] = string_len(word) / (1 - i);
    }
    v[0]
}

@id("exit.first")
fn first(v: borrow Vec<i64>) -> i64
{
    for n in v { return n; }
    0
}

@id("exit.text")
fn text(v: borrow Vec<i64>) -> string
{
    let held = "0b";
    for n in v { break; }
    held
}

@id("exit.bytes")
fn bytes(v: borrow Slice<u8>) -> i64
{
    for n in v { if n == 7u8 { return 1; } else { return 2; } }
    -1
}

@id("exit.nested")
fn nested(v: borrow Vec<i64>) -> i64
{
    let mut total = 0;
    for a in v {
        for b in v {
            total += a * b;
            break;
        }
    }
    total
}

@id("exit.both")
fn both(v: borrow Vec<i64>) -> i64
{
    let mut total = 0;
    for a in v {
        let shown = string_from_i64(a);
        if string_len(shown) > 1 { return 70 + total; } else { total = a; break; }
    }
    total
}

@id("exit.vectors")
fn vectors() -> i64
{
    let v: Vec<i64> = [3, 4];
    let wide: Vec<i64> = [12];
    let none: Vec<i64> = [];
    first(v) * 10000 + first(none) + nested(v) * 100 + both(v) + both(wide) + string_len(text(v))
}

@id("exit.records")
fn records() -> i64
{
    let mut items = vec_push<Pair>(vec_with_capacity<Pair>(2usize), Pair { x: 1, y: 2 });
    items = vec_push<Pair>(items, Pair { x: 3, y: 4 });
    let mut total = 0;
    for item in items { total += item.y; break; }
    total
}

@id("item.note")
record Note { @id("item.note.text") text: string, @id("item.note.size") size: i64, }

@id("exit.notes")
fn notes() -> Vec<Note>
{
    let mut notes = vec_push<Note>(vec_with_capacity<Note>(2usize), Note { text: "abc", size: 5 });
    notes = vec_push<Note>(notes, Note { text: "d", size: 6 });
    notes
}

@id("exit.first-note")
fn first_note(all: own Vec<Note>, less: i64) -> i64
{
    let rest = vec_into_iter<Note>(all);
    for own note in rest { return string_len(note.text) / (note.size - less); }
    0
}

@id("exit.skipped-note")
fn skipped_note(all: own Vec<Note>) -> i64
{
    let rest = vec_into_iter<Note>(all);
    let mut total = 0;
    for own note in rest {
        total += note.size;
        if string_len(note.text) == 3 { continue; } else { break; }
    }
    total
}

@id("exit.owned")
fn owned() -> i64
{
    first_note(notes(), 4) * 100 + skipped_note(notes())
}

@id("exit.owned-failure")
fn owned_failure() -> i64
{
    first_note(notes(), 5)
}

@id("exit.view")
fn view() -> i64
{
    let v = [7u8, 8u8];
    bytes(array_as_slice(v))
}

@id("exit.failure")
fn exit_failure() -> i64
{
    let v: Vec<i64> = [0];
    let held = "owner";
    for n in v { return string_len("x" + string_from_i64(n)) / n + string_len(held); }
    1
}

@id("temporary.break")
fn temporary_break() -> i64
{
    let mut t = 0;
    while t < 9 {
        t = t + string_len("a" + string_from_i64(t));
        if t > 5 { break; } else { continue; }
    }
    t
}

@id("temporary.return")
fn temporary_return() -> i64
{
    let held = "owner";
    for i in 0..5 {
        if string_from_i64(i) == "3" { return i + string_len(held); }
    }
    0
}

@id("temporary.failure")
fn temporary_failure() -> i64
{
    let mut t = 0;
    while t < 9 {
        t = t + string_len("a" + string_from_i64(t));
        if t > 5 { return 1 / (t - t); }
    }
    t
}

@id("guard.gap")
fn gap(x: i64) -> i64
{
    match x { 1..=3 => 0, 4..6 if x == 5 => 1, 4..=6 => 2, _ => 3, }
}

@id("guard.chain")
fn chain(x: i64) -> i64
{
    match x { a if a > 6 => 0, b if b > 4 && b > 5 => 1, c if c > 1 && c > 2 && c > 0 && c < 4 => 2, _ => 3, }
}

@id("guard.return")
fn guard_return(x: i64) -> i64
{
    if x == 9 { return 5; }
    match x { 0..=9 if x > 0 && x < 9 => 0, 10..=19 if x > 11 && x < 19 => 1, _ => 3, }
}

@id("guard.all")
fn guards() -> i64
{
    let mut total = 0;
    for x in 0..8 { total = total * 4 + gap(x); }
    for x in 0..8 { total = total + chain(x) * (x + 1); }
    total * 100 + guard_return(9) * 27 + guard_return(4) * 9 + guard_return(12) * 3 + guard_return(10)
}

@id("app.main")
fn main() -> i64
{
    vectors() + records() + view()
}
"#;

/// Every case; the flag says whether the Core Wasm text lane admits it.
const CASES: &[(&str, &str, bool)] = &[
    ("vector.push", "ok|151", false),
    ("vector.element", "ok|34", false),
    ("vector.set", "ok|4", false),
    ("vector.index-failure", "semaprax.vec.v1|2", false),
    ("vector.value-failure", "semaprax.arithmetic.v1|4", false),
    ("exit.vectors", "ok|32175", false),
    ("exit.records", "ok|2", false),
    ("exit.owned", "ok|311", false),
    ("exit.owned-failure", "semaprax.arithmetic.v1|4", false),
    ("exit.view", "ok|1", false),
    ("exit.failure", "semaprax.arithmetic.v1|4", false),
    ("temporary.break", "ok|6", true),
    ("temporary.return", "ok|8", true),
    ("temporary.failure", "semaprax.arithmetic.v1|4", true),
    ("guard.all", "ok|4937441", true),
];

pub(super) fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("owned-text-loop-exits.spx")).unwrap()
}

#[test]
fn owned_text_loop_exits_roundtrip() {
    assert_roundtrip(SOURCE);
}

pub(super) fn assert_roundtrip(source: &str) {
    let ast = program(source);
    let errors = verify::verify(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    hir::validate(&hir::resolve(&ast).unwrap()).unwrap();
    let canonical = format::canonical(&ast);
    let again = program(&canonical);
    assert_eq!(format::canonical(&again), canonical);
    let json = graph::to_json(&ast).unwrap();
    assert_eq!(json, graph::to_json(&again).unwrap());
    graph::verify_json(&again, &json).unwrap();
}

/// Only a counter step no iteration reaches may stay unreferenced.
#[test]
fn an_unreferenced_status_source_is_still_refused() {
    use semaprax::cleanup_plan::{EdgeCondition, StatusLane};
    let resolved = hir::resolve(&program(SOURCE)).unwrap();
    hir::validate(&resolved).unwrap();
    for id in ["exit.first", "exit.nested", "vector.push"] {
        let mut hostile = resolved.clone();
        let function = hostile
            .functions
            .iter_mut()
            .find(|function| function.id.as_str() == id)
            .unwrap();
        let plan = &mut function.cleanup_plan;
        let referenced = |source: &semaprax::cleanup_plan::StatusSourceId| {
            plan.edges.iter().any(|edge| {
                matches!(&edge.condition, EdgeCondition::StatusZero(id) | EdgeCondition::StatusNonzero(id) if id == source)
            })
        };
        let free = plan
            .status_sources
            .iter()
            .filter(|source| !referenced(&source.id))
            .count();
        assert_eq!(free, usize::from(id != "vector.push"), "{id}");
        // A forged identity in a referenced source leaves it undeclared.
        let index = plan
            .status_sources
            .iter()
            .position(|source| referenced(&source.id))
            .unwrap();
        plan.status_sources[index].id.lane = StatusLane::ContractFalse;
        assert!(hir::validate(&hostile).is_err(), "{id}");
    }
}

#[test]
fn owned_text_loop_exits_interpreter() {
    assert_interpreter(SOURCE, CASES);
}

pub(super) fn assert_interpreter(source: &str, cases: &[(&str, &str, bool)]) {
    let fixture = Fixture::new(&format::canonical(&program(source)));
    for (id, expected, _) in cases {
        let options = InterpreterOptions::default();
        let result = interpreter::interpret(&fixture.source, id, &[], &options)
            .or_else(|_| {
                interpreter::internal_strings::interpret(&fixture.source, id, &[], &options)
            })
            .unwrap();
        let envelope: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
        let outcome = &envelope["payload"]["outcome"];
        let observed = if result.returned {
            format!("ok|{}", outcome["value"].as_str().unwrap())
        } else {
            format!(
                "{}|{}",
                outcome["status"]["domain_id"].as_str().unwrap(),
                outcome["status"]["code"]
            )
        };
        assert_eq!(&observed, expected, "{id}");
    }
    fixture.cleanup();
}

/// Each call must release every allocation, also when it fails.
#[test]
fn owned_text_loop_exits_native_settlement() {
    assert_native_settlement(SOURCE, CASES);
}

/// A vector that grows moves its storage. The old storage counts as freed and the
/// new one as allocated, so the last release finds the pointer in the table.
pub(super) const TRACKED_REALLOC: &str = r#"
static __attribute__((unused)) void *fixture_realloc(void *pointer, size_t size) {
    size_t slot = 0;
    void *moved = fixture_malloc(size);
    if (pointer == NULL) return moved;
    while (slot < 512 && fixture_table[slot].pointer != pointer) ++slot;
    REQUIRE(slot < 512);
    (void)memcpy(moved, pointer,
        fixture_table[slot].size < size ? fixture_table[slot].size : size);
    fixture_free(pointer);
    return moved;
}
#define SPX_VEC_REALLOC fixture_realloc
"#;

pub(super) fn assert_native_settlement(source: &str, cases: &[(&str, &str, bool)]) {
    if !command_available("clang") {
        return;
    }
    let generated = semaprax::codegen::emit_c(&program(source)).unwrap();
    let mut probe = format!(
        "{}\n#define FIXTURE_TRACK_CALLOC\n{}\n{TRACKED_REALLOC}\n{generated}\n#undef malloc\n#undef calloc\n#undef free\nint main(void) {{\nREQUIRE(fixture_binary_stdout());\nstruct spx_status_entry entries[32]; struct spx_context context={{0}}; REQUIRE(spx_context_init(&context,19,entries,32,NULL,NULL,NULL));\n",
        include_str!("../support/native_fixture_stdio.c"),
        include_str!("../native_owned_utf8_settlement_v1/allocations.c")
    );
    let mut expected = String::new();
    for (id, observation, _) in cases {
        let symbol = crate::native_names::declaration(id);
        probe.push_str(&format!(
            r#"{{ int64_t value=INT64_MIN; spx_status_token token={symbol}(&context,&value);
    if(token==0) (void)printf("{id}|ok|%lld\n",(long long)value);
    else {{ const struct spx_normalized_status *status=spx_status_resolve(&context,token);
        REQUIRE(value==INT64_MIN && status!=NULL);
        (void)printf("{id}|%s|%u\n",status->domain_id,(unsigned)status->code); }}
    REQUIRE(fixture_live==0 && fixture_allocations==fixture_frees); }}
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

/// The #3021 survey built the whole file for the default Web package.
/// The narrower Core Wasm export list below skips the vector and row cases.
#[test]
fn owned_text_loop_exits_default_web() {
    // vectors() + records() + view()
    super::printing_web::default_prints(SOURCE, 32175 + 2 + 1, "");
}

#[test]
fn owned_text_loop_exits_core_wasm() {
    assert_core_wasm(SOURCE, CASES);
}

pub(super) fn assert_core_wasm(source: &str, cases: &[(&str, &str, bool)]) {
    if !command_available("node") {
        return;
    }
    let ast = program(source);
    let admitted = cases.iter().filter(|(_, _, wasm)| *wasm);
    let ids: Vec<String> = admitted.clone().map(|(id, ..)| (*id).to_owned()).collect();
    let expected: String = admitted
        .map(|(id, observation, _)| format!("{id}|{observation}\n"))
        .collect();
    let artifact =
        wasm::internal_strings::emit_text_toolkit_module(&ast, &ids, Default::default()).unwrap();
    let script = format!(
        "import {{readFileSync}} from 'node:fs';\nimport {{instantiate}} from './runtime.mjs';\nconst api=await instantiate(new Uint8Array(readFileSync('app.wasm')));\nlet last;\nfor(let round=0;round<4;round++){{last='';for(const id of {}){{const r=api.call(id);last+=id+'|'+(r.kind==='success'?'ok|'+r.value:r.domain+'|'+r.code)+'\\n';}}}}\nprocess.stdout.write(last);\n",
        serde_json::to_string(&ids).unwrap()
    );
    let mut fixture = Fixture::new(source);
    fixture.write("app.wasm", artifact.wasm_bytes());
    fixture.write("runtime.mjs", artifact.runtime_source());
    let script = fixture.write("probe.mjs", script);
    let output = std::process::Command::new("node")
        .current_dir(&fixture.root)
        .arg(script)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    fixture.cleanup();
}
