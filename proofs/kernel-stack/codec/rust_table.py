"""Opt-in controls for the scalar emitter's string table and active segment.

Only pinned compiler fragments enter the standalone Rust harness. The input
is a literal visit sequence, not a parsed program. Vec stands in for successful
CappedVec output. The minimal diagnostic, expression and layout types supply
only what the selected code reads. The owned and text export lists are empty.
This does not test traversal, allocation failure, host imports or a full module.
"""

import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
FRAMES = runpy.run_path(str(HERE / "rust_frames.py"))
I32 = runpy.run_path(str(HERE / "rust_i32.py"))

BASE = b"""const STRING_DATA_BASE: u32 = 1024;
/// Fixed import indexes on the scalar-only string path (no owned adapters).
const STRING_IMPORT_BASE_NEW: u32 = 7;
"""
TABLE = b"""#[derive(Default)]
struct StringData {
    offsets: HashMap<String, u32>,
    bytes: Vec<u8>,
}

impl StringData {
    fn end(&self, additional: usize) -> Result<u32, Diagnostic> {
        self.bytes
            .len()
            .checked_add(additional)
            .and_then(|len| u32::try_from(len).ok())
            .and_then(|len| STRING_DATA_BASE.checked_add(len))
            .ok_or_else(|| Diagnostic::io("SPX-W116", "string literal table exceeds memory32"))
    }

    fn intern(&mut self, value: &str) -> Result<(), Diagnostic> {
        if self.offsets.contains_key(value) {
            return Ok(());
        }
        // Check the exclusive end before allocating or recording an offset.
        self.end(value.len())?;
        let offset = self.end(0)?;
        self.offsets.insert(value.to_owned(), offset);
        self.bytes.extend_from_slice(value.as_bytes());
        Ok(())
    }
}
"""
CALL = b"""fn call_import(output: &mut impl ByteOutput, index: u32) {
    output.push(0x10);
    write_u32(output, index);
}
"""
MEMORY = b"""    if !owned_plans.is_empty() || uses_strings || !text_exports.is_empty() {
        let mut memories = crate::bounded_output::CappedVec::new();
        write_u32(&mut memories, 1);
        if text_exports.is_empty() {
            // Active data must fit at instantiation, before a host can grow memory.
            memories.push(0x00);
            write_u32(&mut memories, string_data.end(0)?.div_ceil(65_536));
        } else {
            let pages = text_exports::FIXED_MEMORY_PAGES;
            memories.extend([0x01, pages, pages]); // fixed scratch plus private KMP table
        }
        section(&mut module, 5, memories);
    }
"""
DATA = b"""    if uses_strings {
        let mut data = crate::bounded_output::CappedVec::new();
        write_u32(&mut data, 1);
        data.push(0x00); // active segment, memory 0
        data.push(0x41); // i32.const
        write_i32(&mut data, STRING_DATA_BASE as i32);
        data.push(0x0b); // end of init expression
        write_u32(&mut data, string_data.bytes.len() as u32);
        data.extend_bytes(&string_data.bytes);
        section(&mut module, 11, data);
    }
"""
FIXED = b"pub(super) const FIXED_MEMORY_PAGES: u8 = 3;\n"


def _extract(source):
    markers = (
        b"const STRING_DATA_BASE:", b"const STRING_IMPORT_BASE_NEW:",
        b"struct StringData {", b"impl StringData {", b"fn call_import(",
        b"fn emit_scalar_module(", b"fn has_authored_aggregate(",
        b"section(&mut module, 11, data);",
    )
    if any(source.count(m) != 1 for m in markers):
        raise ValueError("missing or ambiguous scalar table binding")
    pins = BASE, TABLE, CALL, MEMORY, DATA
    if any(source.count(p) != 1 for p in pins):
        raise ValueError("review the literal table and scalar sections")
    if not (source.index(b"fn emit_scalar_module(") < source.index(MEMORY)
            < source.index(DATA) < source.index(b"fn has_authored_aggregate(")):
        raise ValueError("scalar section placement changed")
    return tuple(source[source.index(p):source.index(p) + len(p)] for p in pins)


def binding():
    """Check all pins, even when only generating the companion Lean unit."""
    wasm = ROOT / "src/wasm.rs"
    base, table, call, memory, data = _extract(wasm.read_bytes())
    if (wasm.parent / "wasm/text_exports.rs").read_bytes().count(FIXED) != 1:
        raise ValueError("review the fixed text export constant")
    frames = FRAMES["binding"]()
    writer, sites = I32["binding"]()
    arm = I32["ARM"]
    if arm.count(sites) != 1:
        raise ValueError("scalar expression arm changed")
    return b"\n".join((
        frames, writer, base, table, call,
        b"mod text_exports {", FIXED, b"}",
        br"""
use std::collections::HashMap;
mod bounded_output { pub type CappedVec = Vec<u8>; }
#[derive(Debug)]
struct Diagnostic { code: &'static str }
impl Diagnostic {
    fn io(code: &'static str, _: &str) -> Self { Self { code } }
}
enum ResolvedExprKind { String(String) }
struct Layout<'a> { string_data: Option<&'a StringData> }
fn operand(output: &mut impl ByteOutput, layout: Layout, expr: &ResolvedExprKind)
    -> Result<(), Diagnostic>
{
    match expr {
""", arm, br"""
    }
    Ok(())
}
fn sections(string_data: &StringData, uses_strings: bool) -> Result<Vec<u8>, Diagnostic> {
    let owned_plans: [(); 0] = [];
    let text_exports: [(); 0] = [];
    let mut module = Vec::new();
""", memory, data, b"    Ok(module)\n}",
    ))


def drift_controls():
    source = (ROOT / "src/wasm.rs").read_bytes()
    changes = (
        (BASE, BASE.replace(b"1024", b"1025")),
        (BASE, BASE.replace(b"= 7;", b"= 8;")),
        (TABLE, TABLE + TABLE),
        (TABLE, TABLE[:-8]),
        (TABLE, TABLE.replace(b".checked_add(additional)", b".checked_add(0)")),
        (TABLE, TABLE.replace(b"u32::try_from(len).ok()", b"Some(len as u32)")),
        (TABLE, TABLE.replace(b"self.end(value.len())?;", b"")),
        (TABLE, TABLE.replace(b"contains_key(value)", b"contains_key(\"\")")),
        (TABLE, TABLE.replace(b"let offset = self.end(0)", b"let offset = self.end(1)")),
        (TABLE, TABLE.replace(b"self.bytes.extend_from_slice(value.as_bytes());", b"")),
        (CALL, CALL.replace(b"0x10", b"0x11")),
        (MEMORY, MEMORY.replace(b"div_ceil(65_536)", b"div_ceil(65_535)")),
        (DATA, DATA.replace(b"if uses_strings", b"if !uses_strings")),
        (DATA, DATA.replace(b"0x00", b"0x01")),
        (DATA, DATA.replace(b"write_i32", b"write_u32")),
        (DATA, DATA.replace(b"0x0b", b"0x00")),
        (DATA, DATA.replace(b"len() as u32", b"len() as u16 as u32")),
        (DATA, DATA.replace(b"data.extend_bytes(&string_data.bytes);", b"")),
        (DATA, DATA.replace(b"11, data", b"10, data")),
    )
    for old, new in changes:
        if source.count(old) != 1 or old == new:
            raise AssertionError("missing table drift site")
        try:
            _extract(source.replace(old, new, 1))
        except ValueError:
            continue
        raise AssertionError(f"unnoticed Rust drift: {new!r}")
    return len(changes)


# Inputs are stdin data, never Rust syntax. Offset 8192 follows 7168 bytes.
CASES = (
    (False, ()),
    (True, ()),
    (True, ("", "")),
    (True, ("", "é", "é", "e\u0301", "\0", "a\0b", "😀", "", "a\0b")),
    (True, ("x" * 7168, "y" * 8192, "x" * 7168, "")),
    (True, ("a" * 64512, "")),
    (True, ("a" * 64512, "b")),
    (True, ("a" * 65536, "é")),
)


def reference(enabled, values):
    unsigned, immediate = FRAMES["leb"], I32["immediate"]

    def section(tag, contents):
        return bytes([tag]) + unsigned(len(contents)) + contents

    offsets = {}
    payload = bytearray()
    for value in values:
        if value not in offsets:
            offsets[value] = 1024 + len(payload)
            payload.extend(value)
    end = 1024 + len(payload)
    yield len(offsets).to_bytes(4, "little") + end.to_bytes(4, "little")
    if enabled:
        pages = (end + 65535) // 65536
        memory = section(5, b"\x01\x00" + unsigned(pages))
        data = b"\x01\x00" + immediate(1024) + b"\x0b" + unsigned(len(payload)) + payload
        yield memory + section(11, data)
    else:
        yield b""
    for value in values:
        yield immediate(offsets[value]) + immediate(len(value)) + b"\x10\x07"


DRIVER = br"""
use std::io::{Read, Write};
fn number(input: &mut impl Read) -> u32 {
    let mut bytes = [0; 4];
    input.read_exact(&mut bytes).unwrap();
    u32::from_le_bytes(bytes)
}
fn frame(out: &mut impl Write, bytes: &[u8]) {
    out.write_all(&(bytes.len() as u32).to_le_bytes()).unwrap();
    out.write_all(bytes).unwrap();
}
fn main() {
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    let cases = number(&mut input);
    for _ in 0..cases {
        let enabled = number(&mut input) != 0;
        let mut table = StringData::default();
        let mut expressions = Vec::new();
        for _ in 0..number(&mut input) {
            let mut bytes = vec![0; number(&mut input) as usize];
            input.read_exact(&mut bytes).unwrap();
            let text = String::from_utf8(bytes).unwrap();
            table.intern(&text).unwrap();
            expressions.push(ResolvedExprKind::String(text));
        }
        let end = table.end(0).unwrap();
        let available = (u32::MAX - end) as usize;
        assert_eq!(table.end(available).unwrap(), u32::MAX);
        for extra in [available + 1, usize::MAX] {
            assert_eq!(table.end(extra).unwrap_err().code, "SPX-W116");
        }
        let meta = [(table.offsets.len() as u32).to_le_bytes(), end.to_le_bytes()].concat();
        frame(&mut out, &meta);
        frame(&mut out, &sections(&table, enabled).unwrap());
        for expr in &expressions {
            let mut bytes = Vec::new();
            operand(&mut bytes, Layout { string_data: Some(&table) }, expr).unwrap();
            frame(&mut out, &bytes);
        }
        let missing = ResolvedExprKind::String("absent".to_owned());
        for string_data in [None, Some(&table)] {
            let mut bytes = Vec::new();
            let error = operand(&mut bytes, Layout { string_data }, &missing).unwrap_err();
            assert_eq!(error.code, "SPX-W116");
            assert!(bytes.is_empty());
        }
    }
}
"""


def run(unit):
    wire = bytearray(len(CASES).to_bytes(4, "little"))
    expected = bytearray()
    for enabled, strings in CASES:
        values = [s.encode("utf-8") for s in strings]
        wire.extend(enabled.to_bytes(4, "little"))
        wire.extend(len(values).to_bytes(4, "little"))
        for value in values:
            wire.extend(len(value).to_bytes(4, "little"))
            wire.extend(value)
        for frame in reference(enabled, values):
            expected.extend(len(frame).to_bytes(4, "little"))
            expected.extend(frame)
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target, prefix="rust-table-") as work:
        source, binary = Path(work) / "table.rs", Path(work) / "table"
        source.write_bytes(unit + DRIVER)
        subprocess.run(["rustc", "--edition=2021", source, "-o", binary], check=True,
                       cwd=work, env=dict(os.environ, TMPDIR=work), timeout=60)
        actual = subprocess.check_output([binary], input=wire, cwd=work, timeout=10)
    if actual != expected:
        raise AssertionError("Rust table, active section or string operands differ")


def lean_unit(*, headers=False):
    here = Path(__file__).resolve().parent
    names = ("RustTable.lean", "RustData.lean", "RustLiterals.lean")
    return b"\n".join((I32["lean_unit"](headers=headers), *((here / name).read_bytes() for name in names)))


def main():
    unit = binding()
    if sys.argv[1:] == ["--lean"]:
        sys.stdout.buffer.write(lean_unit())
        return
    if len(sys.argv) != 1:
        raise SystemExit("usage: rust_table.py [--lean]")
    rejected = drift_controls()
    run(unit)
    print(f"Rust literal table passed {len(CASES)} sequences and {rejected} drift controls")


if __name__ == "__main__":
    main()
