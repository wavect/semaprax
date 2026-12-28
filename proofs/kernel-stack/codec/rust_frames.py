"""Opt-in source and byte controls for the Wasm framing helpers.

Compile only the reviewed Vec<u8> sink and five contiguous Rust helpers.
The caller supplies a trusted rustc. Successful appends and lengths fitting
u32 are assumed. No capped output, full emitter or receipt claim is made.
"""

from pathlib import Path
import os
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[3]
SOURCE = ROOT / "src/wasm.rs"
SINK = b"""trait ByteOutput: std::ops::Deref<Target = [u8]> {
    fn push(&mut self, value: u8);
    fn extend_bytes(&mut self, values: &[u8]);
}

impl ByteOutput for Vec<u8> {
    fn push(&mut self, value: u8) {
        Vec::push(self, value);
    }
    fn extend_bytes(&mut self, values: &[u8]) {
        self.extend_from_slice(values);
    }
}
"""
HELPERS = b"""fn section(module: &mut impl ByteOutput, id: u8, contents: impl std::ops::Deref<Target = [u8]>) {
    module.push(id);
    write_u32(module, contents.len() as u32);
    module.extend_bytes(&contents);
}

fn write_name(output: &mut impl ByteOutput, value: &str) {
    write_bytes(output, value.as_bytes());
}

fn write_bytes(output: &mut impl ByteOutput, value: &[u8]) {
    write_u32(output, value.len() as u32);
    output.extend_bytes(value);
}

fn write_u32(output: &mut impl ByteOutput, mut value: u32) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        output.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn write_i64(output: &mut impl ByteOutput, mut value: i64) {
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


def _extract(source):
    markers = (
        b"trait ByteOutput:", b"impl ByteOutput for Vec<u8>",
        b"fn section(", b"fn write_name(", b"fn write_bytes(",
        b"fn write_u32(", b"fn write_i64(",
    )
    if any(source.count(marker) != 1 for marker in markers):
        raise ValueError("missing or ambiguous Rust framing definitions")
    if source.count(SINK) != 1 or source.count(HELPERS) != 1:
        raise ValueError("review the Rust Vec sink and section through write_i64")
    sink = source.index(SINK)
    helpers = source.index(HELPERS)
    return source[sink:sink + len(SINK)] + b"\n" + source[helpers:helpers + len(HELPERS)]


def binding():
    """Require the exact source before either execution or proof replay."""
    return _extract(SOURCE.read_bytes())


def drift_controls(unit):
    changes = (
        (b"Vec::push(self, value);", b""),
        (b"self.extend_from_slice(values);", b""),
        (b"module.push(id);", b"module.push(0);"),
        (b"contents.len() as u32", b"contents.len() as u16 as u32"),
        (b"module.extend_bytes(&contents);", b""),
        (b"value.as_bytes()", b"&[]"),
        (b"value.len() as u32", b"value.len() as u8 as u32"),
        (b"output.extend_bytes(value);", b""),
        (b"value & 0x7f", b"value & 0x3f"),
        (b"byte |= 0x80", b"byte |= 0x40"),
        (b"value >>= 7;", b"value >>= 6;"),
        (b"value as u8) & 0x7f", b"value as u8) & 0x3f"),
        (b"value >>= 7;\n        let done", b"value >>= 6;\n        let done"),
        (b"byte & 0x40 == 0", b"byte & 0x20 == 0"),
        (b"byte & 0x40 != 0", b"byte & 0x20 != 0"),
        (b"value == -1", b"value == 1"),
        (b"byte | 0x80", b"byte | 0x40"),
    )
    mutations = [unit[:-16], unit + HELPERS, unit + SINK]
    for old, new in changes:
        if old not in unit:
            raise AssertionError(f"missing drift site {old!r}")
        mutations.append(unit.replace(old, new, 1))
    for index, changed in enumerate(mutations):
        try:
            _extract(changed)
        except ValueError:
            continue
        raise AssertionError(f"accepted drift control {index}")
    return len(mutations)


def boundaries(signed):
    values = {-2**63, 2**63 - 1, -1, 0, 1} if signed else {0, 1, 2**32 - 1}
    for bit in (range(6, 63, 7) if signed else range(7, 32, 7)):
        edge = 1 << bit
        for offset in (-1, 0, 1):
            values.add(edge + offset)
            if signed:
                values.add(-edge + offset)
    return sorted(values)


def leb(value, signed=False):
    # Find the shortest representable width before extracting any digits.
    bits = (~value if value < 0 else value).bit_length() + int(signed)
    width = max(1, (bits + 6) // 7)
    return bytes(((value >> (7 * i)) & 127) | (128 if i + 1 < width else 0)
                 for i in range(width))


LENGTHS = (0, 1, 2, 63, 64, 127, 128, 129, 255, 256, 16383, 16384, 16385,
           65535, 65536, 2097151, 2097152, 2097153)
PREFIX = b"\x00\xff\x80\x01"


def expected():
    for value in boundaries(False):
        yield f"unsigned {value}", leb(value)
    for value in boundaries(True):
        yield f"signed {value}", leb(value, signed=True)
    for i, size in enumerate(LENGTHS):
        payload = (bytes(range(256)) * ((size + 255) // 256))[:size]
        yield f"bytes {size}", leb(size) + payload
        yield f"section {size}", bytes([i % 13]) + leb(size) + payload
        # The byte length, including embedded NUL, differs from scalar count.
        name = "λ😀\0".encode() if size >= 7 else b""
        yield f"name {size}", leb(size) + name + b"x" * (size - len(name))


def harness(unit):
    def array(values, kind):
        return ", ".join(f"{n}{kind}" for n in values).encode()

    return unit + br"""
use std::io::Write;
fn emit(write: impl FnOnce(&mut Vec<u8>)) {
    let mut buffer = vec![0, 255, 128, 1];
    write(&mut buffer);
    let mut out = std::io::stdout().lock();
    out.write_all(&(buffer.len() as u64).to_le_bytes()).unwrap();
    out.write_all(&buffer).unwrap();
}
fn main() {
    for value in [""" + array(boundaries(False), "u32") + br"""] {
        emit(|out| write_u32(out, value));
    }
    for value in [""" + array(boundaries(True), "i64") + br"""] {
        emit(|out| write_i64(out, value));
    }
    for (i, n) in [""" + array(LENGTHS, "usize") + br"""].into_iter().enumerate() {
        let payload: Vec<u8> = (0..n).map(|i| i as u8).collect();
        emit(|out| write_bytes(out, &payload));
        emit(|out| section(out, (i % 13) as u8, payload));
        let mut name = if n >= 7 { String::from("\u{3bb}\u{1f600}\0") } else { String::new() };
        name.push_str(&"x".repeat(n - name.len()));
        emit(|out| write_name(out, &name));
    }
}
"""


def run(unit):
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target, prefix="rust-frames-") as work:
        source = Path(work) / "writer.rs"
        binary = Path(work) / "writer"
        source.write_bytes(harness(unit))
        subprocess.run(["rustc", "--edition=2021", source, "-o", binary], check=True,
                       cwd=work, env=dict(os.environ, TMPDIR=work), timeout=60)
        # Compare one frame at a time, keeping large raw output off the heap.
        with tempfile.TemporaryFile(dir=work) as output:
            subprocess.run([binary], check=True, stdout=output, cwd=work, timeout=10)
            output.seek(0)
            count = 0
            for label, suffix in expected():
                size = len(PREFIX) + len(suffix)
                if (output.read(8) != size.to_bytes(8, "little")
                        or output.read(len(PREFIX)) != PREFIX
                        or output.read(len(suffix)) != suffix):
                    raise AssertionError(f"Rust frame mismatch at {label}")
                count += 1
            if output.read(1):
                raise AssertionError("unexpected trailing Rust output")
    return count


def main():
    unit = binding()
    if len(sys.argv) != 1:
        raise SystemExit("usage: rust_frames.py")
    rejected = drift_controls(unit)
    count = run(unit)
    print(f"Rust framing passed {count} byte comparisons and {rejected} drift controls")


if __name__ == "__main__":
    main()
