//! `record Row { name: string, found: Option<i64> }`: a record that owns a
//! `string`, `Bytes` or `Vec` also holds `Option` and `Result` of Copy scalars,
//! and declared variants whose payloads are Copy scalars.

use super::owned_string_loops_v1::support::Fixture;
use crate::native_names::declaration as symbol;
use semaprax::interpreter::{self, InterpreterOptions};
use semaprax::{codegen, format, graph, hir, parse, verify, wasm};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

const TEXT: &str = r#"module test.outcomes;

@id("row")
record Row {
    @id("row.name")
    name: string,
    @id("row.found")
    found: Option<i64>,
    @id("row.state")
    state: Result<u8, char>,
}

@id("held")
record Held {
    @id("held.row")
    row: Row,
    @id("held.last")
    last: Option<bool>,
}

@id("row.make")
fn make(value: i64) -> Row {
    let found = if value > 0 { Option<i64>::Some { value: value } } else { Option<i64>::None {} };
    Row { name: string_concat("ab", "c"), found: found, state: Result<u8, char>::Err { error: 'x' } }
}

@id("row.measure")
fn measure(row: borrow Row) -> i64 {
    let found = match row.found { Option::Some { value } => value, Option::None {} => 50, };
    let state = match row.state { Result::Ok { value } => 100, Result::Err { error } => if error == 'x' { 200 } else { 0 }, };
    found + state + string_len(row.name)
}

@id("row.forward")
fn forward(row: own Row) -> Row {
    row
}

@id("row.take")
fn take(row: own Row) -> i64 {
    match own row {
        Row { name: name, found: found, state: state } => {
            let value = match found { Option::Some { value } => value, Option::None {} => 0, };
            value * 10 + string_len(name)
        },
    }
}

@id("held.take")
fn unpack(held: own Held) -> i64 {
    let last = match held.last { Option::Some { value } => if value { 1000 } else { 0 }, Option::None {} => 0, };
    match own held { Held { row: Row { name: name, found: found, state: state }, last: kept } => last + string_len(name), }
}

@id("row.failure")
fn failure() -> i64 {
    let row = Row { name: string_concat("ab", "c"), found: Option<i64>::Some { value: 1 / 0 }, state: Result<u8, char>::Ok { value: 1u8 } };
    take(row)
}

@id("app.main")
fn main() -> i64 {
    let row = forward(make(7));
    let first = measure(row);
    let changed = row with { found: Option<i64>::Some { value: 9 }, name: "wide" };
    let second = measure(changed);
    let third = take(changed);
    let empty = make(0);
    let fourth = measure(empty);
    let held = Held { row: empty, last: Option<bool>::Some { value: true } };
    fourth + first + second * 1000 + third * 1000000 + unpack(held) * 1000000000
}
"#;

// 253; 210; 213; 94; 1003.
const TEXT_VALUE: i64 = 253 + 210 + 213_000 + 94_000_000 + 1_003_000_000_000;

const DATA: &str = r#"module test.outcomes;

@id("part")
record Part {
    @id("part.body")
    body: Bytes,
    @id("part.found")
    found: Option<i64>,
    @id("part.byte")
    byte: Option<u8>,
}

@id("part.make")
fn make(value: i64) -> Part {
    Part { body: bytes_zeroed(3usize), found: Option<i64>::Some { value: value }, byte: Option<u8>::None {} }
}

@id("part.measure")
fn measure(part: borrow Part) -> i64 {
    let byte = match part.byte { Option::Some { value } => 100, Option::None {} => 3, };
    match part.found { Option::Some { value } => value + byte, Option::None {} => byte, }
}

@id("part.size")
fn size(part: own Part) -> i64 {
    let view = bytes_as_slice(part.body);
    if byte_len(view) == 3usize { 5 } else { 0 }
}

@id("part.forward")
fn forward(part: own Part) -> Part {
    part
}

@id("part.take")
fn take(part: own Part) -> i64 {
    match own part {
        Part { body: body, found: found, byte: byte } => match found { Option::Some { value } => value * 10, Option::None {} => 5, },
    }
}

@id("part.failure")
fn failure() -> i64 {
    let part = Part { body: bytes_zeroed(3usize), found: Option<i64>::Some { value: 1 / 0 }, byte: Option<u8>::None {} };
    take(part)
}

@id("app.main")
fn main() -> i64 {
    let part = forward(make(4));
    let first = measure(part);
    first + take(part) * 1000 + size(make(1)) * 1000000
}
"#;

const DATA_VALUE: i64 = 7 + 40_000 + 5_000_000;

const MARKS: &str = r#"module test.marks;

@id("mark")
variant Mark {
    @id("mark.free")
    Free,
    @id("mark.at")
    At {
        @id("mark.at.line")
        line: i64,
        @id("mark.at.kept")
        kept: bool,
    },
}

@id("note")
record Note {
    @id("note.name")
    name: string,
    @id("note.mark")
    mark: Mark,
}

@id("blob")
record Blob {
    @id("blob.mark")
    mark: Mark,
    @id("blob.body")
    body: Bytes,
}

@id("rows")
record Rows {
    @id("rows.first")
    first: Option<i64>,
    @id("rows.items")
    items: Vec<i64>,
    @id("rows.mark")
    mark: Mark,
    @id("rows.state")
    state: Result<u8, char>,
}

@id("mark.make")
fn mark(value: i64) -> Mark {
    if value > 0 { Mark::At { line: value, kept: value > 5 } } else { Mark::Free {} }
}

@id("mark.line")
fn line(mark: Mark) -> i64 {
    match mark { Mark::At { line, kept } => if kept { line } else { 0 - line }, Mark::Free {} => 50, }
}

@id("note.make")
fn note(value: i64) -> Note {
    Note { name: string_concat("ab", "c"), mark: mark(value) }
}

@id("note.measure")
fn measure(note: borrow Note) -> i64 {
    line(note.mark) * 10 + string_len(note.name)
}

@id("note.take")
fn take(note: own Note) -> i64 {
    match own note { Note { name: name, mark: held } => line(held) * 10 + string_len(name), }
}

@id("blob.make")
fn blob(value: i64) -> Blob {
    Blob { mark: mark(value), body: bytes_zeroed(3usize) }
}

@id("blob.forward")
fn forward(blob: own Blob) -> Blob {
    blob
}

@id("blob.measure")
fn weigh(blob: borrow Blob) -> i64 {
    line(blob.mark)
}

@id("rows.make")
fn rows(value: i64) -> Rows {
    let empty = vec_with_capacity<i64>(2usize);
    let one = vec_push<i64>(empty, value);
    Rows { first: Option<i64>::Some { value: value }, items: one, mark: mark(value), state: Result<u8, char>::Err { error: 'x' } }
}

@id("rows.measure")
fn sum(rows: borrow Rows) -> i64 {
    let first = match rows.first { Option::Some { value } => value, Option::None {} => 0, };
    let state = match rows.state { Result::Ok { value } => 0, Result::Err { error } => if error == 'x' { 1000 } else { 0 }, };
    first + line(rows.mark) + state + vec_get<i64>(rows.items, 0usize) * 100
}

@id("mark.failure")
fn failure() -> i64 {
    let held = Rows { first: Option<i64>::None {}, items: vec_with_capacity<i64>(2usize), mark: Mark::At { line: 1 / 0, kept: true }, state: Result<u8, char>::Ok { value: 1u8 } };
    sum(held)
}

@id("app.main")
fn main() -> i64 {
    let first = note(7);
    let one = measure(first);
    let changed = first with { mark: Mark::Free {} };
    let two = take(changed);
    let held = forward(blob(3));
    let three = weigh(held);
    let kept = rows(8);
    let four = sum(kept);
    one + two * 1000 + three * 1000000 + four * 1000000000
}
"#;

// 73; 503; -3; 1816.
const MARKS_VALUE: i64 = 73 + 503_000 - 3_000_000 + 1_816_000_000_000;

fn program(source: &str) -> semaprax::ast::Program {
    let parsed = parse(source, Path::new("owned-record-outcomes.spx")).unwrap();
    let report = verify::verify(&parsed);
    assert!(report.is_empty(), "{report:?}");
    parsed
}

fn interpret(fixture: &Fixture, id: &str) -> Value {
    let options = InterpreterOptions::default();
    let report =
        interpreter::internal_strings::interpret(&fixture.source, id, &[], &options).unwrap();
    let envelope: Value = serde_json::from_str(&report.envelope).unwrap();
    envelope["payload"]["outcome"].clone()
}

/// The value, one failure while the record is built, and every owner released.
pub(super) fn agrees(source: &str, prefix: &str, expected: i64) {
    let fixture = Fixture::new(source);
    let outcome = interpret(&fixture, "app.main");
    assert_eq!(outcome["value"], expected.to_string(), "{outcome}");
    let failing = format!("{prefix}.failure");
    assert_ne!(interpret(&fixture, &failing)["kind"], "returned");
    fixture.cleanup();
    backends_agree(source, prefix, expected);
}

/// `agrees` without the interpreter, for a program it does not admit.
pub(super) fn backends_agree(source: &str, prefix: &str, expected: i64) {
    let parsed = program(source);
    let mut fixture = Fixture::new(source);
    let failing = format!("{prefix}.failure");
    let generated = codegen::emit_c(&parsed).unwrap();
    let probe = format!(
        "{}\n#define FIXTURE_TRACK_CALLOC 1\n{}\n{}\n{generated}\n#undef malloc\n#undef calloc\n#undef free\nint main(void) {{\nREQUIRE(fixture_binary_stdout());\nstruct spx_status_entry entries[32]; struct spx_context context={{0}}; REQUIRE(spx_context_init(&context,19,entries,32,NULL,NULL,NULL));\nfor(unsigned i=0;i<4;++i) {{ int64_t value=INT64_MIN; REQUIRE({}(&context,&value)==0); REQUIRE(value==INT64_C({expected})); REQUIRE(fixture_live==0 && fixture_allocations==fixture_frees); }}\nint64_t value=INT64_MIN; REQUIRE({}(&context,&value)!=0); REQUIRE(value==INT64_MIN); REQUIRE(fixture_live==0 && fixture_allocations==fixture_frees);\nreturn 0; }}\n",
        include_str!("../support/native_fixture_stdio.c"),
        include_str!("../native_owned_utf8_settlement_v1/allocations.c"),
        super::owned_text_loop_exits::TRACKED_REALLOC,
        symbol("app.main"),
        symbol(&failing),
    );
    for optimization in ["-O0", "-O2"] {
        assert_eq!(fixture.native(&probe, optimization), "");
    }

    let root = fixture.root.join("web");
    wasm::build_web(&parsed, &root).unwrap();
    std::fs::write(
        root.join("probe.mjs"),
        format!(
            r#"import {{readFile}} from 'node:fs/promises';
import {{instantiateBytes}} from './semaprax.js';
const {{instance}}=await instantiateBytes(await readFile('./app.wasm'),{{maxOwnedByteEntries:16}});
for(let i=0;i<8;i++) {{ const actual=instance.exports.semaprax_main(); if(actual!=={expected}n) throw Error(`expected {expected}, received ${{actual}}`); }}
"#
        ),
    )
    .unwrap();
    let output = Command::new("node")
        .arg(root.join("probe.mjs"))
        .current_dir(&root)
        .output()
        .expect("Node is required for the owned record Wasm gate");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    std::fs::remove_dir_all(root).unwrap();
    fixture.cleanup();
}

#[test]
fn a_record_with_a_string_holds_outcomes_on_every_engine() {
    agrees(TEXT, "row", TEXT_VALUE);
}

#[test]
fn a_record_with_bytes_holds_outcomes_on_every_engine() {
    agrees(DATA, "part", DATA_VALUE);
}

#[test]
fn a_record_with_an_owner_holds_declared_variants_on_every_engine() {
    agrees(MARKS, "mark", MARKS_VALUE);
}

/// A variant of the file that owns stays refused by `check`; the outcomes that own
/// run in `owning_record_outcomes`.
#[test]
fn an_owning_record_holds_owning_outcomes_and_no_owning_variant() {
    for (source, field) in [(TEXT, "found: Option<i64>,"), (DATA, "found: Option<i64>,")] {
        let types = &source[..source
            .find("@id(\"row.make\")")
            .or(source.find("@id(\"part.make\")"))
            .unwrap()];
        let main = "@id(\"app.main\") fn main() -> i64 { 0 }\n@id(\"app.either\") variant Either { @id(\"app.either.a\") A { @id(\"app.either.a.text\") text: string, }, @id(\"app.either.b\") B, }\n";
        program(&format!("{types}{main}"));
        for held in ["Option<string>", "Option<Bytes>", "Either"] {
            let mut source =
                format!("{types}{main}").replacen(field, &format!("found: {held},"), 1);
            source.push_str(if types.contains("Row") {
                "@id(\"app.use\") fn use_it(value: own Row) -> i64 { 0 }\n"
            } else {
                "@id(\"app.use\") fn use_it(value: own Part) -> i64 { 0 }\n"
            });
            let parsed = parse(&source, Path::new("refused.spx")).unwrap();
            let report = verify::verify(&parsed);
            assert_eq!(report.is_empty(), held != "Either", "{held}: {report:?}");
        }
    }
}

/// #4207: one exhaustive `match borrow` arm reads a field of a borrowed record
/// and yields a different, independently owned byte record.
const WINDOWS: &str = r#"module test.windows;

@id("cursor")
record Cursor {
    @id("cursor.data")
    data: Bytes,
    @id("cursor.position")
    position: usize,
}

@id("window")
record Window {
    @id("window.data")
    data: Bytes,
    @id("window.position")
    position: usize,
}

@id("cursor.make")
fn begin(position: usize) -> Cursor {
    Cursor { data: bytes_zeroed(4usize), position: position }
}

@id("window.make")
fn frame(position: usize) -> Window {
    Window { data: bytes_zeroed(3usize), position: position }
}

@id("cursor.step")
fn step(cursor: own Cursor, part: borrow Slice<u8>) -> Cursor {
    match own cursor { Cursor { data, position } => Cursor { data: data, position: position + byte_len(part) }, }
}

@id("cursor.advance")
fn advance(cursor: own Cursor, window: borrow Window) -> Cursor {
    match borrow window {
        Window { data, position } => {
            let view = bytes_as_slice(data);
            step(cursor, byte_range(view, 0usize, position))
        },
    }
}

@id("window.extent")
fn extent(window: borrow Window) -> i64 {
    match borrow window {
        Window { data, position } => {
            let view = bytes_as_slice(data);
            i64_from_usize(byte_len(view)) * 10 + i64_from_usize(position)
        },
    }
}

@id("cursor.finish")
fn finish(cursor: own Cursor) -> i64 {
    match own cursor {
        Cursor { data, position } => {
            let view = bytes_as_slice(data);
            i64_from_usize(byte_len(view)) * 100 + i64_from_usize(position)
        },
    }
}

@id("window.retire")
fn retire(window: own Window) -> i64 {
    match own window { Window { data, position } => i64_from_usize(position), }
}

@id("cursor.failure")
fn failure() -> i64 {
    let window = frame(9usize);
    finish(advance(begin(0usize), window))
}

@id("app.main")
fn main() -> i64 {
    let window = frame(2usize);
    let before = extent(window);
    let first = advance(begin(1usize), window);
    let second = advance(first, window);
    let after = extent(window);
    before + after * 100 + finish(second) * 10000 + retire(window) * 100000000
}
"#;

// 32 before; 32 after both advances; a 4-byte cursor at 1 + 2 + 2; the window
// is still owned by `main` and gives its position up last.
const WINDOWS_VALUE: i64 = 32 + 3_200 + 405 * 10_000 + 2 * 100_000_000;

/// The arm of `cursor.advance` that the refusals replace.
const WINDOWS_ARM: &str = "step(cursor, byte_range(view, 0usize, position))";

fn matches_in<'graph>(node: &'graph Value, found: &mut Vec<&'graph Value>) {
    match node {
        Value::Object(fields) => {
            if fields.get("kind").and_then(Value::as_str) == Some("match") {
                found.push(node);
            }
            fields.values().for_each(|child| matches_in(child, found));
        }
        Value::Array(items) => items.iter().for_each(|child| matches_in(child, found)),
        _ => {}
    }
}

/// The failure is the range past the window's three bytes: the cursor is
/// already staged for `step` and the window is still borrowed by the arm.
#[test]
fn a_borrowed_record_match_yields_an_independent_owner_on_every_engine() {
    agrees(WINDOWS, "cursor", WINDOWS_VALUE);
}

#[test]
fn a_borrowed_record_match_hands_its_result_to_a_binding_or_call() {
    let start = WINDOWS.find("    match borrow window").unwrap();
    let end = start + WINDOWS[start..].find("\n}").unwrap();
    let arm = &WINDOWS[start..end];
    let with_sink = WINDOWS.replace(
        "@id(\"cursor.advance\")",
        "@id(\"cursor.relay\")\nfn relay(cursor: own Cursor) -> Cursor { cursor }\n\n@id(\"cursor.advance\")",
    );
    for expression in [format!("let next = {arm}; next"), format!("relay({arm})")] {
        let source = with_sink.replacen(arm, &expression, 1);
        agrees(&source, "cursor", WINDOWS_VALUE);
    }
}

/// `SPX-H006` "resolved record match arm must produce i64 or bool" was the
/// retained refusal of the program the source verifier had accepted.
#[test]
fn a_borrowed_record_match_with_an_owned_result_is_retained() {
    let checked = semaprax::check(WINDOWS, "windows.spx").unwrap();
    let canonical = format::canonical(&checked);
    let reparsed = parse(&canonical, Path::new("windows.spx")).unwrap();
    assert_eq!(format::canonical(&reparsed), canonical);
    assert!(verify::verify(&reparsed).is_empty());

    let resolved = hir::resolve(&reparsed).unwrap();
    hir::validate(&resolved).unwrap();

    let text = graph::to_json(&reparsed).unwrap();
    assert_eq!(text, graph::to_json(&reparsed).unwrap());
    let document: Value = serde_json::from_str(&text).unwrap();
    let mut found = Vec::new();
    matches_in(&document, &mut found);
    let modes = |scrutinee: &str, result: &str| {
        found
            .iter()
            .filter(|node| {
                node["ownership_mode"] == scrutinee && node["result_ownership_mode"] == result
            })
            .count()
    };
    // `advance` alone borrows its scrutinee and yields an owner; `step` owns
    // both; `extent` borrows and `finish` and `retire` consume for a scalar.
    assert_eq!(modes("borrow", "own"), 1, "{found:?}");
    assert_eq!(modes("own", "own"), 1, "{found:?}");
    assert_eq!(modes("borrow", "value"), 1, "{found:?}");
    assert_eq!(modes("own", "value"), 2, "{found:?}");
    assert_eq!(found.len(), 5, "{found:?}");
}

#[test]
fn a_borrowed_record_match_moves_its_independent_owner_once() {
    let twice = format!("let once = {WINDOWS_ARM};\n            {WINDOWS_ARM}");
    let source = WINDOWS.replacen(WINDOWS_ARM, &twice, 1);
    assert_ne!(source, WINDOWS);
    let found = semaprax::check(&source, "windows-twice.spx").unwrap_err();
    assert!(found.iter().any(|d| d.code == "SPX-O101"), "{found:?}");
}

/// A borrowed field cannot leave the arm as an owner, even through a call.
#[test]
fn a_borrowed_record_match_keeps_its_borrowed_field_inside_the_arm() {
    for escape in [
        "Cursor { data: data, position: position }",
        "step(Cursor { data: data, position: position }, byte_range(view, 0usize, position))",
    ] {
        let source = WINDOWS.replacen(WINDOWS_ARM, escape, 1);
        assert_ne!(source, WINDOWS);
        let parsed = parse(&source, Path::new("windows-escape.spx")).unwrap();
        let found = verify::verify(&parsed);
        assert!(
            found
                .iter()
                .any(|d| d.severity.is_error() && d.code == "SPX-O108"),
            "{escape}: {found:?}"
        );
    }
}
