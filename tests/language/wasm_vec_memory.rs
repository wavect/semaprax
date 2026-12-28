//! Vectors of scalars that a Web module keeps in its own memory.
//!
//! Results and failures agree with the interpreter, and the count of host calls
//! shows which operations stay inside.
use super::wasm_text_memory::{agree_in_the_interpreter, agree_on_the_web, node};
use crate::backend_tools::command_available;

const SOURCE: &str = r#"module test.vec_memory;

@id("vec.numbers")
fn numbers(count: i64, seed: i64) -> Vec<i64>
{
    let mut values = vec_with_capacity<i64>(usize_from_i64(count));
    let mut state = seed;
    for i in 0..count {
        state = (state * 1103 + 12345) % 1000003;
        values = vec_push<i64>(values, state - 500000);
        0
    }
    values
}

@id("vec.mix")
fn mix(values: borrow Vec<i64>) -> i64
{
    let mut check = 0;
    for value in values {
        check = (check * 31 + value) % 1000003;
        0
    }
    check
}

@id("vec.inserted")
fn inserted() -> i64
{
    let mut values = numbers(400, 7);
    for i in 1usize..400usize {
        let item = vec_get<i64>(values, i);
        let mut at = i;
        while at > 0usize && vec_get<i64>(values, at - 1usize) > item {
            let moved = vec_get<i64>(values, at - 1usize);
            values = vec_set<i64>(values, at, moved);
            at = at - 1usize;
            0
        }
        values = vec_set<i64>(values, at, item);
        0
    }
    mix(values)
}

// The elements move to a larger block while the vector grows.
@id("vec.grown")
fn grown() -> i64
{
    let mut values = vec_with_capacity<i64>(0usize);
    for i in 0..3000 {
        if vec_len<i64>(values) == vec_capacity<i64>(values) {
            let more = vec_len<i64>(values) + 1usize;
            values = vec_reserve_exact<i64>(values, more);
            0
        } else {
            0
        }
        values = vec_push<i64>(values, i * i);
        0
    }
    let check = mix(values) * 10000 + i64_from_usize(vec_capacity<i64>(values));
    values = vec_clear<i64>(values);
    values = vec_push<i64>(values, 5);
    check * 10 + mix(values) + i64_from_usize(vec_len<i64>(values))
}

@id("vec.flags")
fn flags() -> i64
{
    let mut flags = vec_with_capacity<bool>(300usize);
    let mut small = vec_with_capacity<u8>(300usize);
    let mut halves = vec_with_capacity<f64>(300usize);
    let mut letters = vec_with_capacity<char>(300usize);
    for i in 0..300 {
        flags = vec_push<bool>(flags, i % 3 == 0);
        small = vec_push<u8>(small, u8_from_i64(i % 256));
        halves = vec_push<f64>(halves, f64_from_i64(0 - i) / 2.0);
        letters = vec_push<char>(letters, if i % 2 == 0 { 'a' } else { '€' });
        0
    }
    let mut check = 0;
    for i in 0usize..300usize {
        check = check * 3 % 1000003 + i64_from_u8(vec_get<u8>(small, i));
        check = check + if vec_get<bool>(flags, i) { 1 } else { 0 };
        check = check + if vec_get<char>(letters, i) == '€' { 2 } else { 0 };
        check = check + if vec_get<f64>(halves, i) < 0.0 - 100.0 { 4 } else { 0 };
        0
    }
    check
}

@id("vec.Point")
record Point {
    @id("vec.Point.x")
    x: i64,
    @id("vec.Point.y")
    y: i64,
}

@id("vec.records")
fn records() -> i64
{
    let mut points = vec_with_capacity<Point>(300usize);
    for i in 0..300 {
        points = vec_push<Point>(points, Point { x: i * 17 % 300, y: i * 3 });
        0
    }
    points = vec_set<Point>(points, 5usize, Point { x: 1000, y: 0 - 1 });
    points = vec_sort<Point>(points);
    let mut check = 0;
    for i in 0usize..vec_len<Point>(points) {
        let point = vec_get<Point>(points, i);
        check = (check * 31 + point.x * 2 + point.y) % 1000003;
        0
    }
    check
}

@id("vec.sorted")
fn sorted() -> i64
{
    let mut values = vec_sort<i64>(numbers(500, 11));
    values = vec_set<i64>(values, 0usize, 1);
    mix(values)
}

// Enough words of each kind that a sort counts their bytes, and few enough that it
// does not.
@id("vec.counted")
fn counted() -> i64
{
    let mut check = 0;
    for size in [127, 128, 700] {
        let mut wide = vec_with_capacity<i64>(700usize);
        let mut narrow = vec_with_capacity<i32>(700usize);
        let mut unsigned = vec_with_capacity<usize>(700usize);
        let mut floats = vec_with_capacity<f64>(700usize);
        let mut small = vec_with_capacity<u8>(700usize);
        let mut state = 11;
        let mut other = 11i32;
        for i in 0..size {
            state = (state * 1103 + 12345) % 1000003;
            other = (other * 1103i32 + 12345i32) % 1000003i32;
            let signed = state - 500000;
            wide = vec_push<i64>(wide, if i == 5 { 0 - 9223372036854775807 } else { signed * 9000000000001 });
            narrow = vec_push<i32>(narrow, (other - 500000i32) * 4001i32);
            unsigned = vec_push<usize>(unsigned, if i == 5 { 18446744073709551615usize } else { usize_from_i64(state) });
            floats = vec_push<f64>(floats, if i % 90 == 0 { -0.0 } else { if i % 90 == 1 { 0.0 } else { f64_from_i64(signed) / 64.0 } });
            small = vec_push<u8>(small, u8_from_i64(state % 256));
            0
        }
        wide = vec_sort<i64>(wide);
        narrow = vec_sort<i32>(narrow);
        unsigned = vec_sort<usize>(unsigned);
        floats = vec_sort<f64>(floats);
        small = vec_sort<u8>(small);
        let mut before = vec_get<i32>(narrow, 0usize);
        for i in 0usize..usize_from_i64(size) {
            let next = vec_get<i32>(narrow, i);
            check = check + (if next < before { 100 } else { 0 }) + (if next < 0i32 { 1 } else { 0 }) + (if next == before { 0 } else { 7 });
            before = next;
            check = (check * 31 + vec_get<i64>(wide, i) % 1000003) % 1000003;
            check = (check * 31 + i64_from_u8(vec_get<u8>(small, i)) + (if vec_get<usize>(unsigned, i) > 500000usize { 1 } else { 0 })) % 1000003;
            let number = vec_get<f64>(floats, i);
            check = check + (if number < 0.0 { 1 } else { if 1.0 / number < 0.0 { 2 } else { 3 } });
            0
        }
        0
    }
    check
}

@id("vec.Shot")
record Shot {
    @id("vec.Shot.team")
    team: i64,
    @id("vec.Shot.speed")
    speed: f64,
    @id("vec.Shot.at")
    at: i64,
}

@id("vec.shots")
fn shots(count: i64) -> Vec<Shot>
{
    let mut out = vec_with_capacity<Shot>(usize_from_i64(count));
    for i in 0..count {
        let speed = if i % 9 == 0 { -0.0 } else { if i % 9 == 1 { 0.0 } else { f64_from_i64(i * 7 % 5 - 2) / 2.0 } };
        out = vec_push<Shot>(out, Shot { team: i * 13 % 4 - 2, speed: speed, at: i });
        0
    }
    out
}

@id("vec.order")
fn order(all: borrow Vec<Shot>) -> i64
{
    let mut check = 0;
    for i in 0usize..vec_len<Shot>(all) {
        let shot = vec_get<Shot>(all, i);
        check = (check * 31 + shot.at) % 1000003;
        0
    }
    check
}

// Equal keys keep the order of `at`, up and down.
@id("vec.by_keys")
fn by_keys(count: i64) -> i64
{
    let down = vec_sort_by<Shot>(shots(count), "team:desc");
    let both = vec_sort_by<Shot>(shots(count), "speed:asc,team:asc");
    let mixed = vec_sort_by<Shot>(shots(count), "team:asc,speed:desc");
    (order(down) * 49 + order(both) * 7 + order(mixed)) % 1000003
}

@id("vec.stable")
fn stable() -> i64
{
    let mut check = 0;
    for count in 0..70 {
        check = (check * 7 + by_keys(count)) % 1000003;
        0
    }
    check
}

// The memory at the start has room for this vector, not for a second one to sort it.
@id("vec.capped")
fn capped() -> i64
{
    mix(vec_sort<i64>(numbers(1500, 5)))
}

// A row moves from the module to its table.
@id("vec.rows")
fn rows() -> i64
{
    let mut table = vec_with_capacity<Vec<i64>>(20usize);
    for i in 0..20 {
        table = vec_push<Vec<i64>>(table, numbers(i + 1, i));
        0
    }
    let mut check = 0;
    for i in 0usize..20usize {
        let row = vec_clone_at<Vec<i64>>(table, i);
        check = (check * 31 + mix(row)) % 1000003;
        0
    }
    check
}

// 150 vectors of 128 KiB at once.
@id("vec.held")
fn held(depth: i64) -> i64
{
    let mut values = vec_with_capacity<i64>(8192usize);
    values = vec_push<i64>(values, depth);
    let below = if depth == 0 { 0 } else { held(depth - 1) };
    values = vec_push<i64>(values, below);
    (below * 3 + vec_get<i64>(values, 0usize) + vec_get<i64>(values, 1usize)) % 1000003
}

@id("vec.many")
fn many() -> i64
{
    held(150)
}

@id("vec.full")
fn full() -> i64
{
    let mut values = vec_with_capacity<i64>(3usize);
    for i in 0..4 {
        values = vec_push<i64>(values, i);
        0
    }
    mix(values)
}

@id("vec.outside")
fn outside() -> i64
{
    let mut values = numbers(3, 1);
    values = vec_set<i64>(values, 3usize, 1);
    mix(values)
}

@id("vec.beyond")
fn beyond() -> i64
{
    let mut values = numbers(3, 1);
    values = vec_reserve_exact<i64>(values, 16777214usize);
    mix(values)
}

@id("vec.kinds")
fn kinds() -> i64
{
    let mut a = vec_with_capacity<i32>(9usize);
    let mut b = vec_with_capacity<u8>(9usize);
    let mut c = vec_with_capacity<bool>(9usize);
    let mut d = vec_with_capacity<f64>(9usize);
    let mut e = vec_with_capacity<usize>(9usize);
    let mut f = vec_with_capacity<char>(9usize);
    for i in 0..9 {
        a = vec_push<i32>(a, if i % 2 == 0 { 0i32 - 7i32 } else { 2147483647i32 });
        b = vec_push<u8>(b, if i % 3 == 0 { 255u8 } else { 7u8 });
        c = vec_push<bool>(c, i % 4 == 1);
        d = vec_push<f64>(d, if i % 2 == 0 { 0.5 } else { -3.25 });
        e = vec_push<usize>(e, 18446744073709551615usize);
        f = vec_push<char>(f, if i % 2 == 0 { 'x' } else { 'é' });
        0
    }
    let mut total = 0;
    let mut sum = 0.0;
    let mut i = 0usize;
    while i < vec_len<i32>(a) {
        total = total * 3 % 1000003 + (if vec_get<i32>(a, i) < 0i32 { 1 } else { 2 });
        total = total + i64_from_u8(vec_get<u8>(b, i)) + (if vec_get<bool>(c, i) { 11 } else { 0 });
        sum = sum + vec_get<f64>(d, i);
        total = total + (if vec_get<usize>(e, i) == 18446744073709551615usize { 5 } else { 0 });
        total = total + (if vec_get<char>(f, i) == 'é' { 13 } else { 1 });
        i = i + 1usize;
        0
    }
    total + (if sum == -10.5 { 1000 } else { 0 })
}

// `left` changes in the outer loop and is only read in the inner ones.
@id("vec.changing")
fn changing() -> i64
{
    let mut left = vec_push<i64>(vec_with_capacity<i64>(9usize), 5);
    let mut right = vec_push<i64>(vec_push<i64>(vec_with_capacity<i64>(4usize), 2), 3);
    let mut total = 0;
    for round in 0..6 {
        let mut i = 0usize;
        while i < vec_len<i64>(left) {
            let mut j = 0usize;
            while j < vec_len<i64>(right) {
                total = (total * 31 + vec_get<i64>(left, i) * vec_get<i64>(right, j)) % 1000003;
                j = j + 1usize;
                0
            }
            i = i + 1usize;
            0
        }
        left = vec_set<i64>(left, 0usize, total);
        left = vec_push<i64>(left, round);
        0
    }
    total
}

// Read and changed in one loop.
@id("vec.both")
fn both() -> i64
{
    let mut v = vec_with_capacity<i64>(40usize);
    v = vec_push<i64>(v, 1);
    let mut total = 0;
    let mut i = 0usize;
    while i < 30usize {
        let next = vec_get<i64>(v, i) * 3 % 101;
        v = vec_push<i64>(v, next);
        total = (total * 3 + next) % 1000003;
        i = i + 1usize;
        0
    }
    total
}

@id("vec.past")
fn past() -> i64
{
    let values = numbers(3, 1);
    let text = string_from_i64(5);
    let mut at = 0usize;
    let mut total = 0;
    while at < 4usize {
        total = total + vec_get<i64>(values, at);
        at = at + 1usize;
        0
    }
    total + string_len(text)
}

@id("vec.Sample")
record Sample {
    @id("vec.Sample.level")
    level: f64,
    @id("vec.Sample.on")
    on: bool,
    @id("vec.Sample.kind")
    kind: u8,
    @id("vec.Sample.count")
    count: usize,
}

@id("vec.samples")
fn samples() -> Vec<Sample>
{
    let mut all = vec_with_capacity<Sample>(40usize);
    for i in 0..40 {
        all = vec_push<Sample>(all, Sample { level: f64_from_i64(i) * 0.5, on: i % 3 == 0, kind: if i % 2 == 0 { 7u8 } else { 250u8 }, count: usize_from_i64(i * i) });
        0
    }
    all
}

@id("vec.fields")
fn fields() -> i64
{
    let mut all = samples();
    let mut check = 0;
    for i in 0usize..40usize {
        let last = vec_get<Sample>(all, 39usize - i);
        let here = vec_get<Sample>(all, i);
        if here.on { check = check + i64_from_u8(last.kind); }
        if last.level > here.level { check = check + 11; }
        check = (check * 31 + i64_from_usize(here.count) + i64_from_u8(here.kind)) % 1000003;
        all = vec_set<Sample>(all, i, Sample { level: last.level, on: !here.on, kind: here.kind, count: last.count + 1usize });
        0
    }
    check
}

@id("vec.absent")
fn absent() -> i64
{
    let all = samples();
    let mut check = 0;
    for i in 38usize..41usize {
        let here = vec_get<Sample>(all, i);
        check = check + i64_from_usize(here.count);
        0
    }
    check
}

"#;

/// Function, observation, and the most host calls for vectors one call may make.
const CASES: &[(&str, &str, u32)] = &[
    ("inserted", "ok|485953", 0),
    ("grown", "ok|73544040956", 0),
    ("flags", "ok|932646", 0),
    // The host notes the fields of the records, once for each type.
    ("records", "ok|921093", 1),
    ("sorted", "ok|464747", 0),
    ("counted", "ok|958854", 0),
    ("stable", "ok|965624", 1),
    ("capped", "ok|573375", 0),
    // The host owns the table and its rows. A copy of a row belongs to the module.
    ("rows", "ok|-133781", 110),
    ("many", "ok|208430", 0),
    ("full", "semaprax.vec.v1|1", 0),
    ("outside", "semaprax.vec.v1|2", 0),
    ("beyond", "semaprax.vec.v1|3", 0),
    ("kinds", "ok|884729", 0),
    ("changing", "ok|833626", 0),
    ("both", "ok|973407", 0),
    ("past", "semaprax.vec.v1|2", 0),
    ("fields", "ok|380428", 1),
    ("absent", "semaprax.vec.v1|2", 1),
];

#[test]
fn vector_cases_in_the_interpreter() {
    agree_in_the_interpreter(SOURCE, CASES);
}

#[test]
fn vector_storage_follows_the_runtime_for_the_same_program() {
    use super::owned_string_loops_v1::support::Fixture;
    use semaprax::wasm;
    use wasmparser::{Operator, Parser, Payload, Validator};

    fn grows_memory(bytes: &[u8]) -> bool {
        Validator::new().validate_all(bytes).unwrap();
        Parser::new(0).parse_all(bytes).any(|payload| {
            let Payload::CodeSectionEntry(body) = payload.unwrap() else {
                return false;
            };
            body.get_operators_reader()
                .unwrap()
                .into_iter()
                .any(|op| matches!(op.unwrap(), Operator::MemoryGrow { .. }))
        })
    }

    let (source, program) = super::wasm_text_memory::program(SOURCE, "grown");
    let core = wasm::emit_module(&program).unwrap();
    assert!(!grows_memory(&core), "standalone vectors use host handles");
    let fixture = Fixture::new(&source);
    let web = fixture.root.join("web");
    wasm::build_web(&program, &web).unwrap();
    assert!(grows_memory(&std::fs::read(web.join("app.wasm")).unwrap()));
}

#[test]
fn web_modules_keep_vectors_in_their_memory() {
    agree_on_the_web(SOURCE, CASES, "vec");
}

/// A loop that only reads a vector looks it up once: the read itself loads the
/// element, and only a wrong index or a vector of the host asks for the length.
#[test]
fn a_loop_reads_elements_without_a_call() {
    use super::owned_string_loops_v1::support::Fixture;
    use wasmparser::{Operator, Parser, Payload};

    let (source, program) = super::wasm_text_memory::program(SOURCE, "grown");
    let fixture = Fixture::new(&source);
    let web = fixture.root.join("web");
    semaprax::wasm::build_web(&program, &web).unwrap();
    let bytes = std::fs::read(web.join("app.wasm")).unwrap();
    let mut reads = 0;
    for payload in Parser::new(0).parse_all(&bytes) {
        let Payload::CodeSectionEntry(body) = payload.unwrap() else {
            continue;
        };
        let operators = body
            .get_operators_reader()
            .unwrap()
            .into_iter()
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        reads += operators
            .windows(7)
            .filter(|window| {
                matches!(&window[0], Operator::I64Load { memarg } if memarg.offset == 16)
                    && matches!(window[1], Operator::Else)
                    && matches!(window[5], Operator::Call { .. })
                    && matches!(window[6], Operator::I64GeU)
            })
            .count();
    }
    assert!(reads > 0);
}

/// Whoever holds the exported memory can write it. The host follows no address
/// of a vector or map that it reads before the whole of it fits.
#[test]
fn a_damaged_vector_or_map_is_refused_before_a_change() {
    if !command_available("node") {
        return;
    }
    let script = r#"import { readFile } from 'node:fs/promises';
import { instantiateBytes } from './semaprax.js';
let memory = null, damage = 0;
const seen = [];
// The table entry of a vector or map, which starts with its handle.
const entry = key => {
  const view = new DataView(memory.buffer);
  for (let at = 262144; at < view.byteLength - 16; at += 8) if (view.getBigInt64(at, true) === key) return view.getUint32(at + 8, true);
  throw new Error('no entry');
};
const wrap = (name, call) => (...values) => {
  if (damage === 0) return call(...values);
  const at = name === 'spx_collection_checked_v2' ? entry(values[2])
    : entry(values[0] ^ ((name === 'spx_vec_sort_v3' ? BigInt(values[1]) : 11n) << 56n));
  // The first word past the header of a block, the reference count, the size.
  const [offset, value] = [null, [8, 0x7fffffff], [4, 0], [0, 25]][damage];
  new DataView(memory.buffer).setUint32(at + offset - (name === 'spx_collection_checked_v2' && damage > 1 ? 16 : 0), value, true);
  const before = Buffer.from(memory.buffer.slice(0));
  try { return call(...values); }
  catch (error) {
    seen.push(`${error.message} ${before.equals(Buffer.from(memory.buffer))}`);
    throw error;
  }
};
const instantiate = WebAssembly.instantiate;
WebAssembly.instantiate = (source, imports) => {
  const env = { ...imports.env };
  for (const name of ['spx_collection_checked_v2', 'spx_vec_sort_v3', 'spx_vec_leaf_reserve_v1']) {
    if (env[name] !== undefined) env[name] = wrap(name, env[name]);
  }
  return instantiate.call(WebAssembly, source, { env });
};
for (damage = 1; damage < 4; damage++) {
  const { instance } = await instantiateBytes(await readFile('./app.wasm'), { maxMemoryBytes: 1 });
  memory = instance.exports.__spx_byte_memory ?? instance.exports.__spx_read_window;
  try { instance.exports.semaprax_main(); } catch {}
}
console.log(seen.join('\n'));
"#;
    let refused = "SEMAPRAX module memory invariant true\n".repeat(3);
    assert_eq!(node(SOURCE, "capped", script), refused);
    assert_eq!(
        node(super::wasm_leaf_memory::SOURCE, "reserved", script),
        refused
    );
    assert_eq!(
        node(super::wasm_text_memory::SOURCE, "full", script),
        refused
    );
}

/// The memory stops growing at the cap of the embedder. The host then holds what
/// has no room, and the program gives the same value.
#[test]
fn an_embedder_caps_the_memory() {
    if !command_available("node") {
        return;
    }
    let script = r#"import { readFile } from 'node:fs/promises';
import { instantiateBytes } from './semaprax.js';
const bytes = await readFile('./app.wasm');
for (const maxMemoryBytes of [undefined, 555417600, 8388608, 2097152, 1]) {
  const { instance } = await instantiateBytes(bytes, { maxMemoryBytes });
  const memory = instance.exports.__spx_byte_memory ?? instance.exports.__spx_read_window;
  const start = memory.buffer.byteLength;
  const value = instance.exports.semaprax_main();
  const most = Math.max(start, maxMemoryBytes ?? 555417600);
  console.log(`${value}`, memory.buffer.byteLength <= most, memory.buffer.byteLength > start);
}
for (const maxMemoryBytes of [0, 1.5, 555417601]) {
  try { await instantiateBytes(bytes, { maxMemoryBytes }); }
  catch (error) { console.log(error.name, error.message); }
}
"#;
    let grown = "208430 true true\n".repeat(4);
    let refused = "RangeError invalid SEMAPRAX memory-byte limit\n".repeat(3);
    assert_eq!(
        node(SOURCE, "many", script),
        format!("{grown}208430 true false\n{refused}")
    );
}
