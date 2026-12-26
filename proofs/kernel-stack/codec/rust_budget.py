"""Source-bound CappedVec and overflow gate controls for RustBudget.lean.

Run python3 -IB rust_budget.py to compile and exercise the Rust excerpts.
Use --lean to emit the standalone proof unit after checking the same pins.
The program and diagnostic types and emit_validated_wasm are fixtures.
No compiler traversal, validation, allocator or nested budget claim is made.
"""

from hashlib import sha256
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
# Contiguous source spans end immediately before the second marker.
PINS = {
    "ledger": ("bounded_output.rs",
        b'use std::cell::{Cell, RefCell};\n',
        b'/// Read or debit the active budget without taking ownership. Validation does\n',
        "20b26388553e80f8af5fb1872e9e9bc65233134aa1dbb35d143702236095b840"),
    "refusal": ("bounded_output.rs",
        b'#[track_caller]\nfn record_refusal(budget: &Budget, length: usize) {\n',
        b'/// A stage belongs to the current budget only. Nested budgets start unlabelled,\n',
        "726e4bcc4a68eeeb200bab66424de94a8a0de9d43bde4a4b5a9994d1cc735892"),
    "reserve": ("bounded_output.rs",
        b'#[track_caller]\nfn reserve(budget: Option<&Budget>, length: usize) -> bool {\n',
        b'pub(crate) fn reserve_active(length: usize) -> bool {\n',
        "1556c1ba102da744e07646c609fd96a16dd12c7d74fca54c8b24063847eb2da3"),
    "floor": ("bounded_output.rs",
        b'pub(crate) fn set_active_floor(floor: usize) -> bool {\n',
        b'// Read-only feature evidence; no ledger reference or reservation authority escapes.\n',
        "1bcdce2173594075c70dd8c7e494b90a4b688c2d0936a32cbd811059820865f0"),
    "sink": ("bounded_output.rs",
        b'fn reserve_optional_sink(captured: Option<&Rc<Budget>>, length: usize) -> bool {\n',
        b'macro_rules! bformat {\n',
        "58829990563ff6d505a21e8eb07a0d0b08687ce7bd72f499b7a69e2221bc51d5"),
    "vector": ("bounded_output.rs",
        b'pub(crate) struct CappedVec {\n',
        b'#[cfg(test)]\nmod tests {\n',
        "2370d864bcb3b1ab4212aebf0e676974d83e00b93359b53c4f0bce01cb1b421e"),
    "optional": ("bounded_output/request_reservation.rs",
        b'//! The complete ordinary optional reservation decision, without a forwarding ABI.\n',
        b'',
        "da94643f10ffe0cb22f356726ca16932ff11a5fcbb344cb58a0db625a48c1670"),
    "adapter": ("wasm.rs",
        b'impl ByteOutput for crate::bounded_output::CappedVec {\n',
        b'pub fn emit_module(program: &Program) -> Result<Vec<u8>, Diagnostic> {\n',
        "f47aff9517a588fb2014cfc6802f6d2d50da3261b705e59fdc1073c846bfa867"),
    "gate": ("target_evidence.rs",
        b'fn bounded_wasm_with_limit(\n',
        b'fn emit_validated_wasm(program: &ResolvedProgram) -> Result<Vec<u8>, Vec<Diagnostic>> {\n',
        "18acf0654fa29aa8dbf91d5002afff7016d6a983534c148b11e4d3806bc3d882"),
}


def extract(name, source):
    _, begin, end, digest = PINS[name]
    if source.count(begin) != 1 or (end and source.count(end) != 1):
        raise ValueError(f"review Rust boundaries for {name}")
    start = source.index(begin)
    span = source[start:source.index(end) if end else None]
    if sha256(span).hexdigest() != digest or (not end and start):
        raise ValueError(f"review Rust budget source for {name}")
    return span


def binding():
    parts = {}
    for name, (path, _, _, _) in PINS.items():
        source = (ROOT / "src" / path).read_bytes()
        parts[name] = extract(name, source)
    frames = runpy.run_path(str(HERE / "rust_frames.py"))["binding"]()
    return b"\n".join((
        b"#![allow(dead_code, unused_imports)]",
        b"mod bounded_output {",
        b"mod request_reservation {", parts["optional"], b"}",
        b"use request_reservation::reserve_optional;",
        parts["ledger"], parts["refusal"], parts["reserve"], parts["floor"],
        parts["sink"], parts["vector"], b"}",
        frames, parts["adapter"], parts["gate"],
    ))


def drift_controls():
    changes = (
        ("optional", b"if length > remaining", b"if length >= remaining"),
        ("optional", b"remaining - length", b"remaining"),
        ("optional", b"overflowed.set(true)", b"overflowed.set(false)"),
        ("optional", b"checked_add(budget.floor.get())", b"checked_add(0)"),
        ("sink", b"current.as_deref()", b"None"),
        ("vector", b"values.len()", b"1"),
        ("adapter", b"self.push(value)", b"self.push(0)"),
        ("ledger", b"floor: Cell::new(0)", b"floor: Cell::new(1)"),
        ("gate", b"if overflowed", b"if !overflowed"),
    )
    for name, old, new in changes:
        source = (ROOT / "src" / PINS[name][0]).read_bytes()
        span = extract(name, source)
        if old not in span:
            raise AssertionError(f"missing drift site {name}: {old!r}")
        try:
            extract(name, source.replace(span, span.replace(old, new, 1), 1))
        except ValueError:
            continue
        raise AssertionError(f"accepted drift in {name}: {old!r}")
    return len(changes)


HARNESS = br"""
use bounded_output::{CappedVec, set_active_floor, with_limit_usage};

type Diagnostic = &'static str;
const MAX_WASM_CORE_BYTES: usize = 16 * 1024 * 1024;
fn bound_error(_: String) -> Diagnostic { "bound" }
enum ResolvedProgram { Frame, Retry }

// Supply an Ok even after a skipped append so that only the production
// overflow check can turn the raw output into a refusal.
fn emit_validated_wasm(program: &ResolvedProgram) -> Result<Vec<u8>, Vec<Diagnostic>> {
    let mut dst = CappedVec::new();
    match program {
        ResolvedProgram::Frame => {
            let tmp = CappedVec::from_slice(&[170, 187]);
            section(&mut dst, 11, tmp);
        }
        ResolvedProgram::Retry => {
            dst.extend([1, 2]);
            dst.push(7);
        }
    }
    Ok(dst.into_vec())
}

fn main() {
    let frame = ResolvedProgram::Frame;
    let retry = ResolvedProgram::Retry;
    let expected = vec![11u8, 2, 170, 187];
    let (bytes, overflow, used) = with_limit_usage(6, || emit_validated_wasm(&frame).unwrap());
    assert_eq!(bytes, expected);
    assert!(!overflow);
    assert_eq!(used, 6);
    assert_eq!(bounded_wasm_with_limit(&frame, 6), Ok(expected));
    assert_eq!(bounded_wasm_with_limit(&frame, 5), Err(vec!["bound"]));
    assert_eq!(bounded_wasm_with_limit(&frame, 4), Err(vec!["bound"]));
    assert_eq!(with_limit_usage(5, || emit_validated_wasm(&frame).unwrap()),
               (vec![11, 2], true, 4));
    assert_eq!(with_limit_usage(1, || emit_validated_wasm(&retry).unwrap()),
               (vec![7], true, 1));
    assert_eq!(bounded_wasm_with_limit(&retry, 1), Err(vec!["bound"]));
    assert_eq!(with_limit_usage(4, || {
        assert!(set_active_floor(1));
        let mut dst = CappedVec::new();
        section(&mut dst, 11, vec![170, 187]);
        dst.into_vec()
    }), (vec![11, 2], false, 2));
}
"""


def main():
    unit = binding()
    if sys.argv[1:] == ["--lean"]:
        wire = (HERE.parent / "core/Wire.lean").read_bytes()
        header = b"namespace CoreBytes\n\nabbrev Bytes := List Nat\n"
        if wire.count(header) != 1:
            raise ValueError("review CoreBytes.Bytes")
        sys.stdout.buffer.write(header + b"end CoreBytes\n" + (HERE / "RustBudget.lean").read_bytes())
        return
    if len(sys.argv) != 1:
        raise SystemExit("usage: rust_budget.py [--lean]")
    rejected = drift_controls()
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target, prefix="rust-budget-") as work:
        source = Path(work) / "budget.rs"
        binary = Path(work) / "budget"
        source.write_bytes(unit + HARNESS)
        subprocess.run(["rustc", "--edition=2021", source, "-o", binary], check=True,
                       cwd=work, env=dict(os.environ, TMPDIR=work), timeout=60)
        subprocess.run([binary], check=True, cwd=work, timeout=10)
    print(f"Rust budget controls passed, including {rejected} source drift refusals")


if __name__ == "__main__":
    main()
