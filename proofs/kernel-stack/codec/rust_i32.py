"""Opt-in source and execution controls for the scalar string i32.const operands.

Only the pinned snippets can enter the Rust unit. Vec appends stand in for
successful output and a length stand-in avoids allocating multi-GiB strings.
This does not validate the rest of the emitter or a compiled module.
"""

import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[3]
WRITER = b"""fn write_i32(output: &mut impl ByteOutput, mut value: i32) {
    loop {
        let byte = (value as u8) & 0x7f;
        value >>= 7;
        let done = (value == 0 && byte & 0x40 == 0) || (value == -1 && byte & 0x40 != 0);
        output.push(if done { byte } else { byte | 0x80 });
        if done {
            break;
        }
    }
}
"""
SITES = b"""            output.push(0x41); // i32.const offset
                               // Both are memory32 bit patterns, but i32.const uses signed LEB128.
            write_i32(output, offset as i32);
            output.push(0x41); // i32.const len
            write_i32(output, value.len() as i32);
"""
ARM = b"""        ResolvedExprKind::String(value) => {
            // A string value is an abstract host handle riding the i64 lane;
            // the handle is freshly allocated for this evaluation.
            let Some(table) = layout.string_data else {
                return Err(Diagnostic::io(
                    "SPX-W116",
                    "string literal reached lowering without string admission",
                ));
            };
            let Some(&offset) = table.offsets.get(value) else {
                return Err(Diagnostic::io(
                    "SPX-W116",
                    "string literal has no data-segment offset",
                ));
            };
""" + SITES + b"""            call_import(output, STRING_IMPORT_BASE_NEW);
        }
"""


def _extract(wasm, scalar):
    if wasm.count(b"fn write_i32(") != 1 or wasm.count(WRITER) != 1:
        raise ValueError("review the signed i32 writer")
    if scalar.count(b"ResolvedExprKind::String(") != 1 or scalar.count(ARM) != 1:
        raise ValueError("review the string offset and length calls")
    start = wasm.index(WRITER)
    site = scalar.index(ARM) + ARM.index(SITES)
    return wasm[start:start + len(WRITER)], scalar[site:site + len(SITES)]


def binding():
    """Require the reviewed writer and contiguous string arm before replay."""
    return _extract((ROOT / "src/wasm.rs").read_bytes(),
                    (ROOT / "src/wasm/scalar_emit.rs").read_bytes())


def drift_controls(writer, sites):
    controls = ((b"0x40", b"0x20"), (b">>= 7", b">>= 6"),
                     (b"value >>= 7", b"value = ((value as u32) >> 7) as i32"),
                     (b"write_i32(output, offset as i32)", b"write_u32(output, offset)"),
                     (b"write_i32(output, value.len() as i32)", b"write_u32(output, value.len() as u32)"),
                     (b"offset as i32", b"offset as i16 as i32"),
                     (b"value.len() as i32", b"offset as i32"),
                     (b"0x41); // i32.const offset", b"0x42); // i64.const offset"),
                     (b"0x41); // i32.const len", b"0x42); // i64.const len"))
    for old, new in controls:
        if old not in writer and old not in sites:
            raise AssertionError(f"missing control at {old!r}")
        try:
            _extract(writer.replace(old, new, 1), ARM.replace(sites, sites.replace(old, new, 1)))
        except ValueError:
            continue
        raise AssertionError(f"unnoticed Rust drift at {old!r}")
    return len(controls)


def immediate(value):
    # Choose the shortest signed width first, independently of the writer's
    # stopping test. Negative integers need the same width as their complement.
    bits = (value if value >= 0 else ~value).bit_length() + 1
    width = (bits + 6) // 7
    return bytes([0x41] + [((value >> (7 * i)) & 127) | (128 if i + 1 < width else 0)
                           for i in range(width)])


def lean_unit(*, headers=False):
    """Reuse the actual writer, reader and codec theorems with private names visible."""
    here = Path(__file__).resolve().parent
    stack = here.parent
    runpy.run_path(str(here / "rust_frames.py"))["binding"]()

    def span(file, start, end):
        text = (stack / file).read_bytes()
        if text.count(start) != 1 or text.count(end) != 1:
            raise ValueError(f"review the proof boundaries in {file}")
        return text[text.index(start):text.index(end)]

    return b"\n".join((
        b"namespace KernelStack",
        span("Encoding.lean", b"private def unsigned ", b"private def indexed "),
        span("Module.lean", b"abbrev Bytes := List Nat", b"private def ascii "),
        b"end KernelStack",
        span("core/Wire.lean", b"namespace CoreBytes\n", b"inductive Op "),
        span("core/Decode.lean", b"private abbrev Reader ",
             b"private def imports " if headers else b"private def countItems "),
        b"end CoreBytes",
        (here / "Immediate.lean").read_bytes(),
        *((span("codec/Framing.lean", b"namespace CoreBytes.Codec", b"end\n\nexample :"),
           b"end\nend CoreBytes.Codec",
           span("codec/Headers.lean", b"namespace CoreBytes.Codec", b"def importBytes "),
           b"end CoreBytes.Codec") if headers else (
           span("codec/Framing.lean", b"namespace CoreBytes.Codec", b"-- The element decoder"),
           b"end\nend CoreBytes.Codec")),
        (here / "RustSigned.lean").read_bytes(),
        (here / "RustI32.lean").read_bytes(),
        (here / "RustI64.lean").read_bytes(),
        (here / "RustFrames.lean").read_bytes(),
    ))


def main():
    writer, sites = binding()
    if sys.argv[1:] == ["--lean"]:
        sys.stdout.buffer.write(lean_unit())
        return
    if len(sys.argv) != 1:
        raise SystemExit("usage: rust_i32.py [--lean]")
    rejected = drift_controls(writer, sites)
    values = [-(1 << 31), -16, -1, 0, 1, 65536, (1 << 31) - 1]
    for bit in (6, 13, 20, 27):
        edge = 1 << bit
        values.extend([-edge - 1, -edge, edge - 1, edge])
    cases = list(zip(values, values[1:] + values[:1]))
    pairs = ", ".join(f"({a}i32, {b}i32)" for a, b in cases).encode()
    unit = b"""
trait ByteOutput { fn push(&mut self, value: u8); }
impl ByteOutput for Vec<u8> { fn push(&mut self, value: u8) { Vec::push(self, value); } }
struct Length(usize);
impl Length { fn len(&self) -> usize { self.0 } }
""" + writer + b"""
fn emit(output: &mut impl ByteOutput, offset: u32, value: Length) {
""" + sites + b"""
}
fn main() {
    for (a, b) in [""" + pairs + b"""] {
        let mut out = Vec::new();
        emit(&mut out, a as u32, Length(b as u32 as usize));
        for byte in out { print!("{byte:02x}"); }
        println!();
    }
}
"""
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target, prefix="rust-i32-") as work:
        source = Path(work) / "writer.rs"
        binary = Path(work) / "writer"
        source.write_bytes(unit)
        subprocess.run(["rustc", "--edition=2021", source, "-o", binary], check=True,
                       cwd=work, env=dict(os.environ, TMPDIR=work), timeout=60)
        actual = subprocess.check_output([binary], cwd=work, timeout=10).splitlines()
    expected = [(immediate(a) + immediate(b)).hex().encode() for a, b in cases]
    if actual != expected:
        raise AssertionError(f"i32.const operands differ: {actual!r} vs {expected!r}")
    print(f"Rust i32 writer passed {len(cases)} offset/length pairs and {rejected} drift controls")


if __name__ == "__main__":
    main()
