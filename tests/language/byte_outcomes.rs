//! The `Option` that `byte_get`, `str_byte_at` or `string_to_i64` returns is an
//! ordinary value: `?`, a return, a record member and a call take it as they
//! take an authored one, on every engine.

use crate::backend_tools::command_available;
use crate::probes::run_cli;
use crate::temp_dir::TempDir;
use std::process::Command;

/// `run`, `run --native` and the built web package, whose own host supplies
/// the byte and text imports that these programs need.
fn engines_print(source: &str, stem: &str, expected: i64) {
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = run_cli(source, stem, native);
        assert!(
            output.status.success(),
            "{stem} native={native}: {output:?}"
        );
        let printed = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        assert_eq!(printed, expected.to_string(), "{stem} native={native}");
    }
    if !command_available("node") {
        return;
    }
    const RUNNER: &str = r#"import { readFile } from "node:fs/promises";
import { instantiateBytes } from "./web/semaprax.js";
const made = await instantiateBytes(await readFile("web/app.wasm"));
console.log(String((made.instance ?? made).exports.semaprax_main()));
"#;
    let dir = TempDir::new("language-byte-outcomes");
    std::fs::write(dir.join("main.spx"), source).unwrap();
    std::fs::write(dir.join("run.mjs"), RUNNER).unwrap();
    for (program, args) in [
        (
            env!("CARGO_BIN_EXE_semaprax"),
            &["build", "main.spx", "--target", "web", "-o", "web"][..],
        ),
        ("node", &["run.mjs"][..]),
    ] {
        let output = Command::new(program)
            .args(args)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{stem} {args:?}: {output:?}");
        if program == "node" {
            let printed = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            assert_eq!(printed, expected.to_string(), "{stem} web");
        }
    }
    dir.close().unwrap();
}

#[test]
fn a_read_byte_passes_every_boundary() {
    engines_print(
        r#"module app.reads;

@id("app.row")
record Row {
    @id("app.row.byte")
    byte: Option<u8>,
    @id("app.row.number")
    number: Option<i64>,
}

@id("app.first")
fn first(text: borrow str) -> Option<u8>
{
    let byte = str_byte_at(text, 0usize)?;
    Option<u8>::Some { value: byte }
}

@id("app.direct")
fn direct(text: borrow str, at: usize) -> Option<u8>
    ensures at < 100usize
{
    str_byte_at(text, at)
}

@id("app.slice")
fn slice(bytes: borrow Slice<u8>, at: usize) -> Option<u8>
{
    byte_get(bytes, at)
}

@id("app.early")
fn early(bytes: borrow Slice<u8>, skip: bool) -> Option<u8>
{
    if skip {
        return byte_get(bytes, 9usize);
    }
    if byte_get(bytes, 0usize)? == 7u8 { byte_get(bytes, 1usize) } else { Option<u8>::None {} }
}

@id("app.pass")
fn pass(seen: Option<u8>) -> Option<u8>
{
    let byte = seen?;
    Option<u8>::Some { value: byte }
}

@id("app.number")
fn number(text: string) -> Option<i64>
{
    string_to_i64(text)
}

@id("app.parsed")
fn parsed(good: bool) -> Option<i64>
{
    if good { string_to_i64("4") } else { string_to_i64("x") }
}

@id("app.twice")
fn twice(good: bool) -> Option<i64>
{
    let value = parsed(good)?;
    Option<i64>::Some { value: value * 2 }
}

@id("app.is")
fn is(seen: Option<u8>, wanted: u8) -> i64
{
    match seen {
        Option::Some { value } => if value == wanted { 1 } else { 7 },
        Option::None => 0,
    }
}

@id("app.int")
fn int(seen: Option<i64>) -> i64
{
    match seen {
        Option::Some { value } if value > 100 => 9,
        Option::Some { value } => value,
        Option::None => 5,
    }
}

@id("app.rows")
fn rows(text: borrow str) -> i64
{
    let row = Row { byte: str_byte_at(text, 1usize), number: string_to_i64("6") };
    let next = row with { byte: str_byte_at(text, 2usize) };
    let kept = row.byte;
    is(row.byte, 98u8) + is(pass(kept), 98u8) * 10 + is(next.byte, 98u8) * 100 + int(next.number) * 1000
}

@id("app.main")
fn main() -> i64
{
    let owned = "ab";
    let text = string_as_str(owned);
    let numbers = [7u8, 8u8];
    let bytes = array_as_slice(numbers);
    let named = str_byte_at(text, 1usize);
    let picked = if byte_len(bytes) == 2usize { byte_get(bytes, 1usize) } else { named };
    let texts = is(first(text), 97u8) + is(direct(text, 1usize), 98u8) * 10 + is(direct(text, 5usize), 98u8) * 100 + is(pass(str_byte_at(text, 0usize)), 97u8) * 1000 + is(pass(str_byte_at(text, 9usize)), 97u8) * 10000 + is(pass(named), 98u8) * 100000;
    let slices = is(slice(bytes, 1usize), 8u8) + is(early(bytes, false), 8u8) * 10 + is(early(bytes, true), 8u8) * 100 + is(picked, 8u8) * 1000;
    let whole = int(number("3")) + int(number("x")) * 10 + int(twice(true)) * 100 + int(twice(false)) * 1000 + int(string_to_i64("300")) * 10000;
    texts + slices * 1000000 + whole * 10000000000 + rows(text) * 1000000000000000
}
"#,
        "reads",
        6_011_958_531_011_101_011,
    );
}

/// An authored `Option<u8>` as the scrutinee of a `match` in an indexed loop.
#[test]
fn an_indexed_loop_matches_an_authored_byte_option() {
    engines_print(
        r#"module app.indexed;

@id("app.count")
fn count(bytes: borrow Slice<u8>) -> usize
{
    let length = byte_len(bytes);
    let mut index = 0usize;
    let mut total = 0usize;
    while index < length {
        total = total + match Option<u8>::None {} {
            Option::Some { value: byte } => if byte == 255u8 { 1usize } else { 0usize },
            Option::None {} => 10usize,
        };
        total = total + match byte_get(bytes, index) {
            Option::Some { value: byte } => if byte == 255u8 { 1usize } else { 0usize },
            Option::None {} => 100usize,
        };
        index = index + 1usize;
        index < length
    }
    total
}

@id("app.main")
fn main() -> i64
{
    let source = [255u8, 1u8, 255u8];
    if count(array_as_slice(source)) == 32usize { 1 } else { 0 }
}
"#,
        "indexed",
        1,
    );
}
