"""Base scalar string linkage, with user signatures supplied as i32/i64 lanes.

Compile only pinned emitter fragments with a trusted rustc. Reuse rust_table's
successful Vec sink and literal arm. Assume the scalar route, no print, owned,
extension or export groups, and no function table. The user-function list and
wasm_type results are inputs. This checks sections 1 and 2, the function type
indices and a literal instruction sequence, not a module or host execution.
"""

from hashlib import sha256
from itertools import product
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
TABLE = runpy.run_path(str(HERE / "rust_table.py"))
leb = TABLE["FRAMES"]["leb"]
SIG = b"""#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct Signature {
    pub(super) params: Vec<u8>,
    pub(super) results: Vec<u8>,
}
"""
CONSTANTS = (
    b"const I32: u8 = 0x7f;", b"const I64: u8 = 0x7e;",
    b"const SCALAR_IMPORT_COUNT: u32 = 7;", b"const STRING_IMPORT_COUNT: u32 = 3;",
    b"const STRING_OPS_IMPORT_COUNT: u32 = 2;", b"const STRING_OPS_V2_IMPORT_COUNT: u32 = 4;",
    b"const STRING_NUMERIC_TEXT_IMPORT_COUNT: u32 = 2;",
)


def between(source, first, after):
    if source.count(first) != 1 or source.count(after) != 1:
        raise ValueError(f"ambiguous scalar binding at {first!r}")
    return source[source.index(first):source.index(after)]


def pinned(source, first, after, digest):
    fragment = between(source, first, after)
    if sha256(fragment).hexdigest() != digest:
        raise ValueError(f"review scalar binding at {first!r}")
    return fragment


def fragments(source, functions):
    if any(source.count(pin) != 1 for pin in (*CONSTANTS, SIG)):
        raise ValueError("review scalar types and import counts")
    intern = pinned(functions, b"pub(super) fn intern_type(", b"pub(super) fn wasm_type(",
                    "d0246ccde9d0fc6bd4a46b83e4a19f3a5c178ae9a8ac4b28f63103c3ce53a836")
    emit = pinned(source, b"fn emit_scalar_module(", b"fn has_authored_aggregate(",
                  "b74cef062ad16c77f174a525af91281d69d46602c4f34e25f04442622ae9e837")
    helper = pinned(source, b"fn function_import(", b"fn section(",
                    "412b20983b1ad87ef901dbaa8542a3a5c72dc40071e2f3503c19d06905d8cb02")
    return (
        *CONSTANTS, SIG, intern, helper, STUBS,
        between(emit, b"    let string_import_base =", b"    let executable_functions ="),
        between(emit, b"    let mut function_types =", b"    // #293 P2-2:"),
        b"    let mut module = Vec::new();",
        between(emit, b"    let mut type_section =", b"    let mut functions ="),
        b"    Ok((module, function_types))\n}\n}",
    )


def sources():
    return ((ROOT / "src/wasm.rs").read_bytes(),
            (ROOT / "src/wasm/function_value.rs").read_bytes())


def binding():
    """Check all Rust pins also when emitting the companion Lean unit."""
    return b"\n".join((
        b"#![allow(dead_code, unused_variables)]", TABLE["binding"](),
        b"mod scalar { use super::*;", *fragments(*sources()),
    ))


# Inactive branches are still compiled. Their stubs panic if reached.
STUBS = br"""
mod owned {
    pub const IMPORT_NAMES: [&str; 0] = [];
    pub fn import_types(_: &mut Vec<super::Signature>,
        _: &mut super::HashMap<super::Signature, u32>) -> Vec<u32> { unreachable!() }
}
mod print_calls {
    pub const IMPORT_NAMES: [&str; 0] = [];
    pub const IMPORT_COUNT: u32 = 0;
    pub struct Prints;
    impl Prints { pub fn signature() -> super::Signature { unreachable!() } }
}
pub struct Param { pub ty: u8 }
pub struct Function { pub params: Vec<Param>, pub return_type: u8 }
fn wasm_type(ty: &u8) -> Result<u8, Diagnostic> {
    assert!(*ty == I32 || *ty == I64);
    Ok(*ty)
}
pub(super) fn links(executable_functions: Vec<(Function, ())>)
    -> Result<(Vec<u8>, Vec<u32>), Diagnostic> {
    let owned_plans: [(); 0] = [];
    let prints: Option<()> = None;
    let uses_strings = true;
    let (uses_string_ops, uses_string_ops_v2, uses_numeric_text) = (false, false, false);
"""

DRIVER = br"""
use std::io::{Read, Write};
fn main() {
    let mut input = Vec::new();
    std::io::stdin().read_to_end(&mut input).unwrap();
    let mut data = input.into_iter();
    let mut out = std::io::stdout().lock();
    while let Some(count) = data.next() {
        let functions = (0..count).map(|_| {
            let n = data.next().unwrap();
            let params = (0..n).map(|_| scalar::Param { ty: data.next().unwrap() }).collect();
            (scalar::Function { params, return_type: data.next().unwrap() }, ())
        }).collect();
        let (mut fragment, indices) = scalar::links(functions).unwrap();
        let mut table = StringData::default();
        table.intern("\u{e9}\0").unwrap();
        let expr = ResolvedExprKind::String("\u{e9}\0".to_owned());
        operand(&mut fragment, Layout { string_data: Some(&table) }, &expr).unwrap();
        for index in indices { write_u32(&mut fragment, index); }
        out.write_all(&(fragment.len() as u32).to_le_bytes()).unwrap();
        out.write_all(&fragment).unwrap();
    }
}
"""

I32, I64 = 127, 126
BASE = (
    (bytes([I64, I64]), bytes([I64])), (bytes([I64]), bytes([I64])),
    (bytes([I32]), b""), (bytes([I32, I32]), bytes([I64])),
    (bytes([I64, I64]), bytes([I32])),
)
IMPORTS = tuple(zip(
    (b"spx_add", b"spx_sub", b"spx_mul", b"spx_div", b"spx_rem", b"spx_neg",
     b"spx_contract_fail", b"spx_string_new", b"spx_string_eq", b"spx_string_clone"),
    (0, 0, 0, 0, 0, 1, 2, 3, 4, 1), strict=True,
))
MAIN = (b"", bytes([I64]))
CASES = (
    (), (MAIN,), (BASE[3], MAIN, BASE[4], BASE[1], MAIN, BASE[0]),
    (MAIN, *((bytes(params), bytes([I32])) for params in product((I32, I64), repeat=7)),
     (bytes([I32]) * 128, bytes([I64])), MAIN),
)


def require(ok):
    if not ok:
        raise ValueError("invalid scalar linkage")


class Reader:
    def __init__(self, data):
        self.data = data

    def take(self, n):
        require(n <= len(self.data))
        value, self.data = self.data[:n], self.data[n:]
        return value

    def u32(self):
        value = 0
        for i in range(5):
            byte = self.take(1)[0]
            value |= (byte & 127) << (7 * i)
            if byte < 128:
                require(value < 2**32 and len(leb(value)) == i + 1)
                return value
        raise ValueError("unterminated u32")

    def vector(self):
        return self.take(self.u32())


def check(fragment, users):
    raw = Reader(fragment)
    require(raw.take(1) == b"\x01")
    types = Reader(raw.vector())
    table = []
    for _ in range(types.u32()):
        require(types.take(1) == b"\x60")
        table.append((types.vector(), types.vector()))
    require(not types.data and table == list(dict.fromkeys((*BASE, *users))))
    require(raw.take(1) == b"\x02")
    imports = Reader(raw.vector())
    require(imports.u32() == len(IMPORTS))
    entries = []
    for name, index in IMPORTS:
        require(imports.vector() == b"env" and imports.vector() == name)
        require(imports.take(1) == b"\x00" and imports.u32() == index)
        entries.append((name, table[index]))
    require(not imports.data)
    immediate = TABLE["I32"]["immediate"]
    operands = immediate(1024) + immediate(3)
    require(raw.take(len(operands)) == operands and raw.take(1) == b"\x10")
    target = raw.u32()
    require(target == 7 and entries[target] == (b"spx_string_new", BASE[3]))
    for signature in users:
        require(raw.u32() == table.index(signature))
    require(not raw.data)


def controls(fragment):
    new = b"spx_string_new"
    # Swap the length-prefixed names while retaining each slot's type.
    left, right = b"\x0e" + new, b"\x10spx_string_clone"
    before, mid = fragment.split(left)
    mid, after = mid.split(right)
    require(fragment.endswith(b"\x10\x07"))
    changes = (
        fragment[:-1] + b"\x08",
        before + right + mid + left + after,
        fragment.replace(new + b"\x00\x03", new + b"\x00\x01"),
        fragment.replace(b"env\x0e" + new, b"bad\x0e" + new),
        fragment.replace(new + b"\x00", new + b"\x01"),
        fragment.replace(b"\x0a\x03env", b"\x09\x03env"),
        fragment.replace(b"\x60\x02\x7f\x7f\x01\x7e", b"\x60\x02\x7f\x7e\x01\x7e"),
        fragment[:-1],
        fragment[:-9],
    )
    for changed in changes:
        require(changed != fragment)
        try:
            check(changed, ())
        except ValueError:
            continue
        raise AssertionError("accepted corrupt linkage")
    return len(changes)


def drift_controls():
    source, functions = sources()
    mutations = (
        (source.replace(b'spx_string_new", string_new', b'spx_string_new", string_eq'), functions),
        (source.replace(b"SCALAR_IMPORT_COUNT: u32 = 7", b"SCALAR_IMPORT_COUNT: u32 = 8"), functions),
        (source.replace(b"write_name(output, module);", b""), functions),
        (source, functions.replace(b"indexes.get(&signature)", b"None")),
    )
    for edited in mutations:
        try:
            fragments(*edited)
        except ValueError:
            continue
        raise AssertionError("unnoticed Rust linkage drift")
    return len(mutations)


def run(unit):
    wire = bytearray()
    for users in CASES:
        wire.append(len(users))
        for params, result in users:
            wire.append(len(params))
            wire.extend(params + result)
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target, prefix="rust-links-") as work:
        source, binary = Path(work) / "links.rs", Path(work) / "links"
        source.write_bytes(unit + DRIVER)
        subprocess.run(["rustc", "--edition=2021", source, "-o", binary], check=True,
                       cwd=work, env=dict(os.environ, TMPDIR=work), timeout=60)
        output = Reader(subprocess.check_output([binary], input=wire, cwd=work, timeout=10))
    for users in CASES:
        fragment = output.take(int.from_bytes(output.take(4), "little"))
        check(fragment, users)
        if not users:
            rejected = controls(fragment)
    require(not output.data)
    return rejected


def main():
    unit = binding()
    if sys.argv[1:] == ["--lean"]:
        token = runpy.run_path(str(HERE / "rust_token.py"))
        token["binding"]()
        sys.stdout.buffer.write(b"\n".join((
            token["lean_unit"](headers=True), (HERE / "RustLinks.lean").read_bytes(),
            (HERE / "RustCall.lean").read_bytes(),
        )))
        return
    if len(sys.argv) != 1:
        raise SystemExit("usage: rust_links.py [--lean]")
    drift = drift_controls()
    rejected = run(unit)
    print(f"Rust linkage passed {len(CASES)} signature histories, {rejected} corruptions "
          f"and {drift} source drift controls")


if __name__ == "__main__":
    main()
