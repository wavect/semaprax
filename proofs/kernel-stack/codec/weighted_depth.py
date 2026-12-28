"""Capture scalar depth helpers with rustc. --lean prints the proof and captures.

The trusted harness calls the actual helper module with global zero and the
reviewed Vec sink. It does not derive weights, run the full compiler, establish
placement or prove that Rust, extraction or host execution is correct.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
STACK = HERE.parent
SRC = STACK.parents[1] / "src"
SCALAR = SRC / "wasm/scalar_call_admission.rs"
PIN = "0669e5ea17e546fd068fb5138be0b14ab504acb0674362465f1497b23cdc0b4c"
FRAMES = runpy.run_path(str(HERE / "rust_frames.py"))
I32 = runpy.run_path(str(HERE / "rust_i32.py"))
RESET = bytes.fromhex("41 00 24 00")
PREFIX = bytes.fromhex("00 ff 80 01")

HARNESS = br"""
fn capture(write: impl FnOnce(&mut Vec<u8>)) {
    let mut body = vec![0, 255, 128, 1];
    write(&mut body);
    for b in body { print!("{b:02x}"); }
    println!();
}
fn main() {
    capture(|out| scalar_call_admission::emit_reset(out, 0));
    for units in 1..=256u32 {
        capture(|out| scalar_call_admission::emit_admission(out, 0, units));
        capture(|out| scalar_call_admission::emit_decrement(out, 0, units));
    }
}
"""


def require(ok, message):
    if not ok:
        raise ValueError(message)


def once(source, snippet):
    require(source.count(snippet) == 1, f"review missing or ambiguous {snippet!r}")
    start = source.index(snippet)
    return source[start:start + len(snippet)]


def binding(module):
    require(hashlib.sha256(module).hexdigest() == PIN, "scalar call helper drift")
    wasm = (SRC / "wasm.rs").read_bytes()
    constants = (SRC / "wasm/aggregate/call_admission.rs").read_bytes()
    once(wasm, b"let depth_global_index = if text_exports.is_empty() { 0 } else { 3 };")
    once(wasm, b"scalar_call_admission::emit_admission(&mut body, depth_global_index, units);")
    once(wasm, b"scalar_call_admission::emit_decrement(&mut body, depth_global_index, units);")
    once((SRC / "wasm/scalar_exports.rs").read_bytes(),
         b"super::scalar_call_admission::emit_reset(body, depth_global);")
    return b"\n".join((
        b"#![allow(dead_code)]",
        FRAMES["binding"](),
        once(wasm, I32["WRITER"]),
        once(wasm, b"const I32: u8 = 0x7f;"),
        b"mod aggregate { pub mod call_admission {",
        once(constants, b"pub(crate) const MAX_CALL_DEPTH: i64 = 256;"),
        once(constants, b"pub(crate) const CALL_DEPTH_STATUS: i32 = 18;"),
        b"} }",
        b"mod scalar_call_admission {",
        module,
        b"}",
        HARNESS,
    ))


def capture(unit, scratch):
    with tempfile.TemporaryDirectory(dir=scratch) as dest:
        work = Path(dest)
        source = work / "weighted.rs"
        binary = work / "weighted"
        source.write_bytes(unit)
        subprocess.run(["rustc", "--edition=2021", source, "-o", binary],
                       check=True, cwd=work, env=dict(os.environ, TMPDIR=dest), timeout=60)
        raw = subprocess.check_output([binary], cwd=work, timeout=10)
    rows = [bytes.fromhex(line) for line in raw.decode("ascii").splitlines()]
    require(len(rows) == 513 and all(row.startswith(PREFIX) for row in rows),
            "missing captures or damaged prefix")
    return [row[len(PREFIX):] for row in rows]


def verify(rows):
    require(len(rows) == 513 and rows[0] == RESET, "wrong reset or capture count")
    for u in range(1, 257):
        # Independent shortest-width rule for signed LEB, not Rust's stop test.
        prefix = bytes.fromhex("23 00 41") + FRAMES["leb"](u, signed=True)
        enter = prefix + bytes.fromhex("6a 24 00 23 00 41 80 02 4b 04 40 41 12 10 06 00 0b")
        leave = prefix + bytes.fromhex("6b 24 00")
        require(rows[2*u-1:2*u+1] == [enter, leave], f"wrong bytes for {u} units")


def controls(module, rows):
    changed = module.replace(b"body.push(0x4b);", b"body.push(0x4a);", 1)
    require(changed != module, "missing drift site")
    try:
        binding(changed)
    except ValueError:
        pass
    else:
        raise AssertionError("unnoticed source drift")
    # Row 2u-1 enters and row 2u leaves. Include wrong reset, global,
    # noncanonical or wrong immediate, compare, status, import and decrement.
    mutations = (
        (0, 1, 1), (1, 1, 3), (127, 3, 64), (255, 4, 0), (511, 4, 1),
        (511, -9, 0x4a), (511, -5, 1), (511, -3, 5), (512, -3, 0x6a),
    )
    for index, at, replacement in mutations:
        bad = rows.copy()
        part = bytearray(rows[index])
        require(part[at] != replacement, "ineffective control")
        part[at] = replacement
        bad[index] = bytes(part)
        try:
            verify(bad)
        except ValueError:
            continue
        raise AssertionError(f"accepted mutation at {index}/{at}")
    return len(mutations)


def captures(rows):
    # Check only byte equalities here. The stream and execution theorems
    # are proved once, symbolically. Small groups keep kernel terms short.
    yield "namespace CoreBytes.Codec.WeightedDepth"
    yield f"example : resetBytes = {list(rows[0])} := by rfl"
    for start in range(1, 257, 8):
        units = range(start, start + 8)
        expected = ", ".join(f"(entryBytes {u}, exitBytes {u})" for u in units)
        actual = ",\n".join(f"  ({list(rows[2*u-1])}, {list(rows[2*u])})" for u in units)
        yield f"example : [{expected}] = [\n{actual}] := by rfl"
    yield "end CoreBytes.Codec.WeightedDepth"


def lean_unit(rows):
    def span(path, start, end):
        text = path.read_text()
        require(text.count(start) == text.count(end) == 1, f"review boundaries in {path}")
        return text[text.index(start):text.index(end)]

    # Include the exact transitive definitions for the machine's arithmetic
    # imports, without the unrelated preservation or arithmetic proofs.
    kernel = STACK.parent / "kernel0-lean/Kernel0.lean"
    host = STACK.parent / "wasm-arithmetic/Host.lean"
    core = STACK / "core"
    return "\n".join((
        "namespace Kernel0",
        span(kernel, "inductive ArithOp where", "/-- The six comparison operators."),
        span(kernel, "def i64Min : Int", "/-- On `i64` operands, division truncates"),
        "end Kernel0",
        span(host, "namespace CheckedArith", "private theorem quotient_eq"),
        "end CheckedArith",
        "namespace KernelStack",
        span(STACK / "Encoding.lean", "private def unsigned ", "private def indexed "),
        "end KernelStack",
        (core / "Wire.lean").read_text(),
        span(core / "Numeric.lean", "namespace CoreBytes", "private theorem signed_range"),
        "end CoreBytes",
        (core / "Machine.lean").read_text(),
        (core / "Depth.lean").read_text(),
        span(core / "Decode.lean", "namespace CoreBytes", "private def popTypes "),
        "end CoreBytes",
        *((HERE / (name + ".lean")).read_text()
          for name in ("Immediate", "Opcode", "Stream", "WeightedDepth")),
        *captures(rows),
        "",
    ))


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--lean", action="store_true")
    args = parser.parse_args()
    require(args.scratch.is_absolute() and args.scratch.is_dir(), "absolute scratch required")
    module = SCALAR.read_bytes()
    unit = binding(module)
    rows = capture(unit, args.scratch)
    verify(rows)
    mutations = controls(module, rows)
    require(binding(SCALAR.read_bytes()) == unit, "source changed during capture")
    report = dict(weights=256, fragments=len(rows), source_refusals=1,
                  byte_refusals=mutations, rust_sha256=hashlib.sha256(unit).hexdigest(),
                  capture_sha256=hashlib.sha256(b"".join(rows)).hexdigest())
    print(json.dumps(report, sort_keys=True), file=sys.stderr if args.lean else sys.stdout)
    if args.lean:
        sys.stdout.write(lean_unit(rows))


if __name__ == "__main__":
    main()
