//! Texts, maps and sets that a Web module keeps in its own memory.
//!
//! Results and failures agree with the interpreter, the count of host calls
//! shows which operations stay inside, and limits count the texts of both sides.
use super::owned_string_loops_v1::support::Fixture;
use crate::backend_tools::command_available;
use semaprax::interpreter::{self, InterpreterOptions};
use semaprax::{parse, verify, wasm};
use std::path::Path;

pub(super) const SOURCE: &str = r#"module test.text_memory;

@id("text.hash")
fn hash(text: borrow str) -> i64
{
    let view = str_as_bytes(text);
    let mut value = 7;
    for byte in view {
        value = (value * 31 + i64_from_u8(byte)) % 1000003;
        0
    }
    value
}

@id("text.numbers")
fn numbers() -> i64
{
    let mut total = 0;
    let mut value = 1;
    for i in 0..19 {
        total = total + hash(string_as_str(string_from_i64(value))) + hash(string_as_str(string_from_i64(0 - value - i)));
        value = if i < 18 { value * 10 } else { value };
        0
    }
    total = total + hash(string_as_str(string_from_i64(0 - 9223372036854775807 - 1)));
    total + hash(string_as_str(string_from_usize(0usize))) + hash(string_as_str(string_from_usize(18usize)))
}

// Two texts grow from one shared text. Neither may see the other's bytes.
@id("text.forked")
fn forked() -> i64
{
    let mut total = 0;
    let mut left = "seed é ";
    for i in 0..150 {
        let mut right = string_slice(left, 0, string_len(left));
        right = string_concat(right, "right");
        left = string_concat(left, string_from_i64(i));
        total = (total * 7 + hash(string_as_str(right)) + hash(string_as_str(left))) % 1000003;
        0
    }
    total
}

@id("text.lines")
fn lines() -> i64
{
    let mut text = "";
    for i in 0..500 {
        text = string_concat(text, string_from_i64(i * 37 - 900));
        text = string_concat(text, ";");
        0
    }
    let size = string_len(text);
    let mut start = 0;
    let mut total = 0;
    while start < size {
        let end = string_find(text, ";", start);
        let part = string_slice(text, start, end);
        total = total + match string_to_i64(part) { Option::Some { value } => value, Option::None {} => 1000000, };
        start = end + 1;
        0
    }
    total
}

@id("text.kept")
fn kept() -> i64
{
    let mut texts = vec_with_capacity<string>(300usize);
    for i in 0..300 {
        texts = vec_push<string>(texts, string_concat("line ", string_from_i64(i)));
        0
    }
    i64_from_usize(vec_len<string>(texts))
}

@id("text.outside")
fn outside() -> i64
{
    let text = string_concat("abc", string_from_i64(1));
    string_len(string_slice(text, 2, 5))
}

@id("text.inside")
fn inside() -> i64
{
    let text = string_concat("é", string_from_i64(1));
    string_len(string_slice(text, 1, 3))
}

@id("text.long")
fn long() -> i64
{
    let mut text = "0123456789abcdef";
    for i in 0..21 {
        let half = string_slice(text, 0, string_len(text));
        text = string_concat(text, half);
        0
    }
    string_len(text)
}

@id("text.weigh")
fn weigh(data: borrow Slice<u8>) -> i64
{
    let mut total = 0;
    for byte in data {
        total = total + i64_from_u8(byte);
        0
    }
    total
}

// The memory grows between reads of a window and a write to what it holds.
@id("text.grown")
fn grown() -> i64
{
    let mut values = vec_with_capacity<i64>(64usize);
    for i in 0..64 {
        values = vec_push<i64>(values, i);
        0
    }
    let mut text = "0123456789abcdef";
    let mut total = 0;
    for i in 0..15 {
        for at in 0..64 {
            total = total + vec_get<i64>(values, usize_from_i64(at));
            0
        }
        let half = string_slice(text, 0, string_len(text));
        text = string_concat(text, half);
        values = vec_set<i64>(values, 63usize, i * 1000);
        0
    }
    let mut bytes = bytes_zeroed(64usize);
    total = total + weigh(bytes_as_slice(bytes));
    let more = string_slice(text, 0, string_len(text));
    text = string_concat(text, more);
    bytes = bytes_set(bytes, 63usize, 9u8);
    total = total + weigh(bytes_as_slice(bytes));
    total * 10000000 + string_len(text)
}

@id("text.counted")
fn counted() -> i64
{
    let mut counts = map_new(500usize);
    let mut seed = 7;
    for i in 0..4000 {
        seed = (seed * 1103 + 12345) % 1000003;
        counts = map_add(counts, string_concat("é-word", string_from_i64(seed % 400)), i % 7);
        0
    }
    let mut check = i64_from_usize(map_len(counts));
    for i in 0usize..map_len(counts) {
        check = (check * 31 + map_value_at(counts, i) + hash(string_as_str(map_key_at(counts, i)))) % 1000003;
        0
    }
    check
}

// Keys arrive in order, backwards and mixed, and leave from both ends.
@id("text.removed")
fn removed() -> i64
{
    let mut texts = map_new<i64, string>(300usize);
    let mut seen = set_new<string>(300usize);
    for i in 0..100 {
        texts = map_set<i64, string>(texts, i, string_from_i64(i * i));
        texts = map_set<i64, string>(texts, 0 - i, string_concat("low", string_from_i64(i)));
        texts = map_set<i64, string>(texts, i * 37 % 100, "again");
        seen = set_insert<string>(seen, string_from_i64(i * 37 % 100));
        0
    }
    for i in 0..60 {
        texts = map_remove<i64, string>(texts, 0 - 99 + i);
        texts = map_remove<i64, string>(texts, 99 - i);
        texts = map_remove<i64, string>(texts, i * 1000);
        seen = set_remove<string>(seen, string_from_i64(i));
        0
    }
    let mut check = i64_from_usize(map_len<i64, string>(texts)) * 1000 + i64_from_usize(set_len<string>(seen));
    for i in 0 - 50..50 {
        check = (check * 31 + hash(string_as_str(map_get_or<i64, string>(texts, i, "none")))) % 1000003;
        check = check + if set_has<string>(seen, string_from_i64(i)) { 1 } else { 0 };
        0
    }
    check
}

// A map finds its keys by their hash. The multiples of a large Fibonacci number all
// have nearly the same one, so that no search may rely on it.
@id("text.hashed")
fn hashed() -> i64
{
    let mut check = 7;
    for step in [1, 1548008755920, 4294967296] {
        let mut counts = map_new<i64, i64>(3000usize);
        let mut seed = 7;
        for i in 0..4000 {
            seed = (seed * 1103 + 12345) % 1000003;
            counts = map_set<i64, i64>(counts, (seed % 900 - 450) * step, i);
            if i % 3 == 0 { counts = map_remove<i64, i64>(counts, (seed % 700 - 350) * step); }
            0
        }
        check = (check * 31 + i64_from_usize(map_len<i64, i64>(counts))) % 1000003;
        for i in 0 - 460..460 {
            check = (check * 31 + map_get_or<i64, i64>(counts, i * step, 5000)) % 1000003;
            check = check + if map_has<i64, i64>(counts, i * step) { 1 } else { 0 };
            0
        }
        for i in 0usize..map_len<i64, i64>(counts) {
            check = (check * 31 + map_value_at<i64, i64>(counts, i)) % 1000003;
            0
        }
        0
    }
    check
}

// Text keys of every short length and of some long ones that differ in one byte.
@id("text.lengths")
fn lengths() -> i64
{
    let mut counts = map_new<string, i64>(3000usize);
    let mut key = "";
    for i in 0..40 {
        for d in 0..10 {
            let start = string_slice(key, 0, i);
            counts = map_add(counts, string_concat(start, string_from_i64(d)), i * d + 1);
            let end = string_slice(key, 0, i);
            counts = map_add(counts, string_concat(string_from_i64(d), end), i + d);
            0
        }
        key = string_concat(key, "x");
        0
    }
    let mut check = i64_from_usize(map_len(counts));
    for i in 0usize..map_len(counts) {
        check = (check * 31 + map_value_at(counts, i) + hash(string_as_str(map_key_at(counts, i)))) % 1000003;
        0
    }
    check * 1000 + map_get_or(counts, "xxxxxxxxxxxx7", 0) + map_get_or(counts, "xxxxxxxxxxxy7", 0)
}

@id("text.full")
fn full() -> i64
{
    let mut counts = map_new<string, i64>(3usize);
    for i in 0..4 {
        counts = map_set<string, i64>(counts, string_from_i64(i), i);
        0
    }
    i64_from_usize(map_len<string, i64>(counts))
}

@id("text.over")
fn over() -> i64
{
    let mut counts = map_new(3usize);
    counts = map_add(counts, "a", 9223372036854775807);
    counts = map_add(counts, "a", 1);
    map_get_or(counts, "a", 0)
}

// The parts and the keys come from one shared text.
@id("text.words")
fn words() -> i64
{
    let mut text = "";
    for i in 0..300 {
        text = string_concat(text, "the cat and the dog ");
        text = string_concat(text, string_from_i64(i % 7));
        text = string_concat(text, " ");
        0
    }
    let mut counts = map_new<string, i64>(100usize);
    let parts = text.split(" ");
    for word in parts {
        counts = map_add(counts, word, 1);
        0
    }
    let mut check = 0;
    for (k, v) in counts {
        check = (check * 31 + string_len(k) * 7 + v) % 1000003;
        0
    }
    check
}

// The first and last scalar of each length, one text each and all joined.
@id("text.characters")
fn characters() -> i64
{
    let mut text = "";
    let mut total = 0;
    for i in 0..60 {
        for c in "\u{0}\u{7f}\u{80}\u{7ff}\u{800}\u{d7ff}\u{e000}\u{ffff}\u{10000}\u{10ffff}" {
            let one = string_from_char(c);
            total = (total * 7 + hash(string_as_str(one)) + i) % 1000003;
            text = string_concat(text, string_from_char(c));
            0
        }
        0
    }
    total * 10000000 + hash(string_as_str(text))
}

// Each pair differs at its start, past the first eight bytes, at its end or not.
@id("text.reads")
fn reads() -> i64
{
    let texts: Vec<string> = [
        "", "a", "é€\u{1F600}", " \t\u{b}abcdefgh\n ", "abcdefgh", "abcdefghi", "abcdefgé",
        "abcdefghabcdefghabcdefghi", "abcdefghabcdefghabcdefghj", "bcdefgh", " \r\n ",
    ];
    let mut check = 7;
    for item in texts {
        let left = string_from_str(item);
        let trimmed = string_trim(left);
        check = (check * 31 + string_len_chars(left) * 100 + string_len(trimmed)) % 1000003;
        for at in 0..string_len(left) {
            check = (check * 31 + string_byte_at(left, at)) % 1000003;
        }
        for other in texts {
            let right = string_from_str(other);
            let starts = if string_starts_with(left, right) { 1 } else { 0 };
            let holds = if string_contains(left, right) { 2 } else { 0 };
            let same = if left == right { 4 } else { 0 };
            check = (check * 31 + starts + holds + same + 10 * string_compare(left, right)) % 1000003;
        }
    }
    check
}

@id("text.past")
fn past() -> i64
{
    let text = string_concat("abc", string_from_i64(1));
    string_byte_at(text, 3) + string_byte_at(text, 4)
}

@id("text.before")
fn before() -> i64
{
    let text = string_concat("abc", string_from_i64(1));
    string_byte_at(text, string_find(text, "z", 0))
}

// A join ends both texts. One that ends its block grows there, and a text that
// shares the block keeps its own bytes.
@id("text.joined")
fn joined() -> i64
{
    let mut text = "";
    let mut check = 0;
    for i in 0..60 {
        text = string_concat(text, "");
        let same = string_slice(text, 0, string_len(text));
        text = string_concat(text, "é, ");
        text = string_concat(text, string_from_i64(i));
        let other = string_concat(same, "other");
        let start = if i % 7 == 0 { "0123456789" } else { "<" };
        let twice = string_concat(start, string_slice(text, 0, string_len(text)));
        check = (check * 31 + hash(string_as_str(other)) + hash(string_as_str(twice))) % 1000003;
        text = string_concat(text, string_concat(twice, ">"));
        if string_len(text) > 3000 { text = string_slice(text, string_len(text) - 9, string_len(text)); }
        0
    }
    check * 1000 + string_len(string_concat(string_concat("", ""), string_concat("a", "")))
}

@id("text.pairs")
fn pairs(left: borrow str, right: borrow str) -> i64
{
    let mut same = 0;
    let mut i = 0usize;
    while i64_from_usize(i) < str_len_bytes(left) + 2 {
        let mut j = 0usize;
        while i64_from_usize(j) < str_len_bytes(right) + 1 {
            let a = match str_byte_at(left, i) { Option::None {} => 1u8, Option::Some { value } => value, };
            let b = match str_byte_at(right, j) { Option::Some { value } => value, _ => 2u8, };
            if a == b { same = same + i64_from_usize(i * 3usize + j) + 1; }
            j = j + 1usize;
            0
        }
        i = i + 1usize;
        0
    }
    same
}

// Views that a loop looks up: of a module text, of a literal, of a part, and one
// that is another in every pass.
@id("text.viewed")
fn viewed() -> i64
{
    let text = string_concat("the cat, ", string_from_i64(987654321));
    let mut check = pairs(string_as_str(text), "a tea, 9") * 7 + pairs("literal", string_as_str(text));
    for i in 0..9 {
        let part = string_slice(text, i, string_len(text) - i);
        check = (check * 31 + hash(string_as_str(part)) + pairs(string_as_str(part), string_as_str(text))) % 1000003;
        0
    }
    check
}

"#;

/// Function, observation, and the most host calls for texts and maps one call may make.
const CASES: &[Case] = &[
    ("numbers", "ok|17844538", 0),
    ("forked", "ok|143581", 0),
    ("lines", "ok|4165750", 0),
    ("kept", "ok|300", 0),
    ("outside", "semaprax.text.v1|1", 0),
    ("inside", "semaprax.text.v1|2", 0),
    // The last joins pass the room of the module, and the host refuses one.
    ("long", "semaprax.runtime.v1|3", 13),
    ("grown", "ok|1203671048576", 20),
    ("counted", "ok|209436", 0),
    ("removed", "ok|670871", 0),
    ("hashed", "ok|509256", 0),
    ("lengths", "ok|731800085", 0),
    // The host takes the map over and gives the status.
    ("full", "semaprax.map.v1|1", 2),
    ("over", "semaprax.map.v1|4", 2),
    ("words", "ok|626734", 0),
    ("characters", "ok|8598070809801", 0),
    ("reads", "ok|235303", 0),
    ("past", "semaprax.text.v1|1", 0),
    ("before", "semaprax.text.v1|1", 0),
    ("joined", "ok|504118001", 0),
    // The host answers for the bytes past the end of a literal.
    ("viewed", "ok|869994", 191),
];

pub(super) fn program(source: &str, name: &str) -> (String, semaprax::ast::Program) {
    let source = format!("{source}@id(\"app.main\")\nfn main() -> i64\n{{\n    {name}()\n}}\n");
    let program = parse(&source, Path::new("text-memory.spx")).unwrap();
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    (source, program)
}

/// Builds the case and returns what `script` prints beside the package.
pub(super) fn node(source: &str, name: &str, script: &str) -> String {
    let (source, program) = program(source, name);
    node_beside(&source, &program, name, script)
}

fn node_beside(source: &str, program: &semaprax::ast::Program, name: &str, script: &str) -> String {
    let fixture = Fixture::new(source);
    let root = fixture.root.join("web");
    wasm::build_web(program, &root).unwrap();
    let bytes = std::fs::read(root.join("app.wasm")).unwrap();
    wasmparser::Validator::new().validate_all(&bytes).unwrap();
    std::fs::write(root.join("probe.mjs"), script).unwrap();
    let output = std::process::Command::new("node")
        .arg("probe.mjs")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::remove_dir_all(&root).unwrap();
    fixture.cleanup();
    String::from_utf8(output.stdout).unwrap()
}

/// Function, observation, and the most host calls of the counted names.
type Case = (&'static str, &'static str, u32);

pub(super) fn agree_in_the_interpreter(source: &str, cases: &[Case]) {
    for (name, expected, _) in cases {
        let (source, _) = program(source, name);
        let fixture = Fixture::new(&source);
        let options = InterpreterOptions {
            max_steps: 5_000_000,
            ..InterpreterOptions::default()
        };
        let result = interpreter::interpret(&fixture.source, "app.main", &[], &options).unwrap();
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
        assert_eq!(&observed, expected, "{name}");
        fixture.cleanup();
    }
}

#[test]
fn text_cases_in_the_interpreter() {
    agree_in_the_interpreter(SOURCE, CASES);
}

#[test]
fn web_modules_keep_texts_in_their_memory() {
    agree_on_the_web(SOURCE, CASES, "bytes|string|collection");
}

/// `counted` names the kinds of imports whose calls count.
pub(super) fn agree_on_the_web(source: &str, cases: &[Case], counted: &str) {
    if !command_available("node") {
        return;
    }
    let script = r#"import { readFile } from 'node:fs/promises';
import { instantiateBytes, semanticStatus } from './semaprax.js';
let calls = 0;
const instantiate = WebAssembly.instantiate;
WebAssembly.instantiate = (source, imports) => {
  const env = {};
  for (const [name, call] of Object.entries(imports.env)) {
    env[name] = /^spx_(COUNTED)_/.test(name)
      ? (...values) => { calls++; return call(...values); } : call;
  }
  return instantiate.call(WebAssembly, source, { env });
};
const { instance } = await instantiateBytes(await readFile('./app.wasm'));
for (let round = 0; round < 3; round++) {
  calls = 0;
  let seen;
  try { seen = `ok|${instance.exports.semaprax_main()}`; }
  catch (error) {
    const status = semanticStatus(error);
    if (status === null) throw error;
    seen = `${status.domain_id}|${status.code}`;
  }
  console.log(`${seen} ${calls}`);
}
"#
    .replace("COUNTED", counted);
    for (name, expected, calls) in cases {
        let text = node(source, name, &script);
        assert_eq!(text.lines().count(), 3, "{name}");
        for line in text.lines() {
            let (seen, count) = line.rsplit_once(' ').unwrap();
            assert_eq!(&seen, expected, "{name}");
            let count = count.parse::<u32>().unwrap();
            assert!(count <= *calls, "{name}: {count} host calls");
        }
    }
}

/// `kept` holds 300 texts and joins one more to another. A limit one lower fails
/// as it does when the host holds every text.
#[test]
fn text_limits_count_the_texts_of_the_module() {
    if !command_available("node") {
        return;
    }
    let text = node(
        SOURCE,
        "kept",
        r#"import { readFile } from 'node:fs/promises';
import { instantiateBytes } from './semaprax.js';
const bytes = await readFile('./app.wasm');
for (const maxOwnedByteEntries of [302, 301]) {
  const { instance } = await instantiateBytes(bytes, { maxOwnedByteEntries });
  try {
    for (let round = 0; round < 3; round++) instance.exports.semaprax_main();
    console.log('ok');
  } catch (error) { console.log(error.message); }
}
"#,
    );
    assert_eq!(
        text,
        "ok
SEMAPRAX owned Bytes live entry limit exceeded
"
    );
}

/// The memory starts with little room and grows only for texts that need it.
#[test]
fn text_memory_grows_on_demand() {
    if !command_available("node") {
        return;
    }
    let script = r#"import { readFile } from 'node:fs/promises';
import { instantiateBytes } from './semaprax.js';
const { instance } = await instantiateBytes(await readFile('./app.wasm'));
const pages = () => instance.exports.__spx_byte_memory.buffer.byteLength / 65536;
const before = pages();
instance.exports.semaprax_main();
const once = pages();
instance.exports.semaprax_main();
console.log(before, once, pages() === once);
"#;
    assert_eq!(node(SOURCE, "numbers", script), "10 10 true\n");
    assert_eq!(node(SOURCE, "grown", script), "10 74 true\n");
}

/// A program that prints keeps its texts, maps and vectors like any other. Only
/// the lines it writes reach the host.
#[test]
fn a_printing_package_keeps_its_values_in_its_memory() {
    let source = r#"module test.printed_words;

permit { process.stdout.write }

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let mut text = "";
    for i in 0..300 {
        text = string_concat(text, "the cat and the dog ");
        text = string_concat(text, string_from_i64(i % 3));
        text = string_concat(text, " ");
        0
    }
    let mut counts = map_new<string, i64>(100usize);
    let mut lengths = vec_with_capacity<i64>(2000usize);
    let parts = text.split(" ");
    for word in parts {
        counts = map_add(counts, word, 1);
        lengths = vec_push<i64>(lengths, str_len_bytes(word));
        0
    }
    for (k, v) in counts {
        println(k + ": " + string_from_i64(v));
        0
    }
    println(string_from_i64(i64_from_usize(vec_len<i64>(lengths))));
    0
}
"#;
    let path = Path::new("printed-words.spx");
    let program = parse(source, path).unwrap();
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    if !command_available("node") {
        return;
    }
    let script = r#"import { readFile } from 'node:fs/promises';
import { instantiateBytes } from './semaprax.js';
const calls = {};
const instantiate = WebAssembly.instantiate;
WebAssembly.instantiate = (source, imports) => {
  const env = {};
  for (const [name, call] of Object.entries(imports.env)) {
    env[name] = (...values) => { calls[name] = (calls[name] ?? 0) + 1; return call(...values); };
  }
  return instantiate.call(WebAssembly, source, { env });
};
const { instance, output } = await instantiateBytes(await readFile('./app.wasm'));
instance.exports.semaprax_main();
process.stdout.write(Buffer.from(output().stdout));
console.log(JSON.stringify(calls));
"#;
    assert_eq!(
        node_beside(source, &program, "printed", script),
        ": 1\n0: 100\n1: 100\n2: 100\nand: 300\ncat: 300\ndog: 300\nthe: 600\n1801\n{}\n"
    );
}

/// An engine may call out for `memory.fill`, which cost more than the read of a
/// byte that it prepared. Stores clear so few bytes.
#[test]
fn a_byte_read_clears_its_result_with_stores() {
    let source = r#"module test.byte_reads;
@id("reads.commas")
fn commas(text: borrow str) -> i64
{
    let view = str_as_bytes(text);
    let mut count = 0;
    for byte in view {
        if byte == 44u8 { count = count + 1; }
        0
    }
    count
}
@id("app.main")
fn main() -> i64
{
    let text = "a,b,c";
    commas(string_as_str(text))
}
"#;
    let program = semaprax::check(source, "byte-reads.spx").unwrap();
    let module = semaprax::wasm::emit_module(&program).unwrap();
    let mut stores = 0;
    for payload in wasmparser::Parser::new(0).parse_all(&module) {
        if let wasmparser::Payload::CodeSectionEntry(body) = payload.unwrap() {
            for operator in body.get_operators_reader().unwrap() {
                match operator.unwrap() {
                    wasmparser::Operator::MemoryFill { .. } => panic!("a small memory.fill"),
                    wasmparser::Operator::I64Store { .. } => stores += 1,
                    _ => {}
                }
            }
        }
    }
    assert!(stores > 0);
}

/// A loop that reads bytes looks their view up once: the read itself loads the byte,
/// and only an index past the end or bytes of the host need a call.
#[test]
fn a_loop_reads_bytes_without_a_call() {
    use wasmparser::Operator;
    let (source, program) = program(SOURCE, "viewed");
    let fixture = Fixture::new(&source);
    let web = fixture.root.join("web");
    wasm::build_web(&program, &web).unwrap();
    let bytes = std::fs::read(web.join("app.wasm")).unwrap();
    std::fs::remove_dir_all(&web).unwrap();
    fixture.cleanup();
    let mut reads = 0;
    for payload in wasmparser::Parser::new(0).parse_all(&bytes) {
        let wasmparser::Payload::CodeSectionEntry(body) = payload.unwrap() else {
            continue;
        };
        let operators = body
            .get_operators_reader()
            .unwrap()
            .into_iter()
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        // The other case starts with the check of the view.
        reads += operators
            .windows(3)
            .filter(|window| {
                matches!(window[0], Operator::I32Load8U { .. })
                    && matches!(window[1], Operator::Else)
                    && matches!(window[2], Operator::LocalGet { .. })
            })
            .count();
    }
    assert!(reads >= 3, "{reads}");
}
