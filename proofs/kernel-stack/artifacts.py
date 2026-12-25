"""Decode the closed Kernel-0 raw Wasm envelope and run its paired Web runtime."""

import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

RUNTIME = Path(__file__).resolve().parents[2] / "src/wasm/browser_runtime.js"
RUNTIME_SHA256 = "7e652c0897a861d850a5077192fe45a99661688234440bc537e288ac909f10a6"
I64, BOOL = 0x7E, 0x7F
NAMES = {I64: "i64", BOOL: "bool"}
BINARY = (bytes([I64, I64]), I64)
UNARY = (bytes([I64]), I64)
GUARD = (bytes([BOOL]), None)
MAIN = (b"", I64)
IMPORTS = (b"add", b"sub", b"mul", b"div", b"rem", b"neg", b"contract_fail")
PROLOGUE = bytes.fromhex(
    "23 00 41 01 6a 24 00 23 00 41 80 02 4b 04 40 41 12 10 06 00 0b"
)
# A false clause: 1 is `requires` and 2 is `ensures`.
REFUSALS = {k: bytes([0x41, k, 0x10, 6, 0, 0x0B]) for k in (1, 2)}
DECREMENT = bytes.fromhex("23 00 41 01 6b 24 00")
LIMIT = 1 << 20


def need(ok, message):
    if not ok:
        raise ValueError(message)


def leb(n, signed=False):
    need(signed or n >= 0, "negative unsigned integer")
    out = bytearray()
    while True:
        byte = n & 127
        n >>= 7
        if n == (-1 if signed and byte & 64 else 0):
            out.append(byte)
            return bytes(out)
        out.append(byte | 128)


class Reader:
    def __init__(self, data):
        self.data, self.pos = data, 0

    def take(self, n):
        end = self.pos + n
        need(end <= len(self.data), "truncated Wasm")
        data = self.data[self.pos : end]
        self.pos = end
        return data

    def byte(self):
        return self.take(1)[0]

    def integer(self, signed=False):
        start, value = self.pos, 0
        for shift in range(0, 64 if signed else 32, 7):
            byte = self.byte()
            value |= (byte & 127) << shift
            if byte < 128:
                if signed and byte & 64:
                    value -= 1 << (shift + 7)
                need(
                    (-(1 << 63) <= value < 1 << 63 if signed else value < 1 << 32)
                    and self.data[start : self.pos] == leb(value, signed),
                    "noncanonical Wasm integer",
                )
                return value
        raise ValueError("oversized Wasm integer")

    def vector(self):
        return self.take(self.integer())

    def done(self):
        need(self.pos == len(self.data), "trailing Wasm bytes")


def signatures(types, functions):
    table = []
    for _ in range(types.integer()):
        need(types.byte() == 0x60, "function type")
        params, results = types.vector(), types.vector()
        need(
            len(results) <= 1 and all(t in NAMES for t in params + results),
            "scalar lanes",
        )
        table.append((params, results[0] if results else None))
    types.done()
    declared = []
    for _ in range(functions.integer()):
        index = functions.integer()
        need(index < len(table) and table[index][1] is not None, "function signature")
        declared.append(table[index])
    functions.done()
    need(len(declared) >= 2 and declared[-1] == MAIN, "entry signature")
    # The emitter interns signatures in first-use order, starting at the imports.
    need(table == list(dict.fromkeys([BINARY, UNARY, GUARD, *declared])), "type table")
    need(sum(len(p) for p, _ in declared) <= LIMIT, "expanded parameter budget")
    return declared[:-1]


def validate_code(code, params, locals_, result, targets):
    """Check all immediates and type both arms without interpreting a branch.

    Returns the end of the body and the start of the `ensures` clauses, which
    the write of the result slot separates.
    """
    r, stack, frames = Reader(code), [], []
    slots = params + locals_
    base = 0
    split = None

    def pop(expected):
        need(len(stack) > base and stack.pop() == expected, "operand stack")

    while r.pos < len(code):
        start = r.pos
        op = r.byte()
        if op == 0x42:
            r.integer(signed=True)
            stack.append(I64)
        elif op == 0x41:
            need(r.byte() in (0, 1), "boolean constant")
            stack.append(BOOL)
        elif op in (0x20, 0x21, 0x22):
            index = r.integer()
            need(index < len(slots), "local index")
            if op == 0x21 and index == len(params):
                need(split is None and not frames, "second result")
                pop(result)
                need(not stack, "function result")
                split = start, r.pos
                continue
            need(index != len(params) or (op == 0x20 and split), "local index")
            if op == 0x20:
                stack.append(slots[index])
            else:
                need(index > len(params), "write to parameter")
                pop(slots[index])
                if op == 0x22:
                    stack.append(slots[index])
        elif op == 0x10:
            index = r.integer()
            need(index < len(targets) and index != 6, "call target")
            args, ret = targets[index]
            for arg in reversed(args):
                pop(arg)
            stack.append(ret)
        elif op == 0x45:
            pop(BOOL)
            stack.append(BOOL)
        elif op == 0x50:
            pop(I64)
            stack.append(BOOL)
        elif op in (0x71, 0x72):
            pop(BOOL)
            pop(BOOL)
            stack.append(BOOL)
        elif op in (0x7C, 0x7D, 0x7E, 0x7F, 0x81, 0x83, 0x84, 0x85, 0x88):
            pop(I64)
            pop(I64)
            stack.append(I64)
        elif op in (0x46, 0x47, 0x51, 0x52, 0x53, 0x55, 0x57, 0x58, 0x59):
            lane = BOOL if op < 0x50 else I64
            pop(lane)
            pop(lane)
            stack.append(BOOL)
        elif op == 0x04:
            pop(BOOL)
            lane = r.byte()
            if lane == 0x40:
                need(r.take(6) == REFUSALS[2 if split else 1], "contract refusal")
                continue
            need(lane in NAMES, "if type")
            frames.append((base, lane, 0x05))
            base = len(stack)
        elif op in (0x05, 0x0B):
            need(frames and len(stack) == base + 1, "branch stack")
            outer, lane, delimiter = frames.pop()
            need(op == delimiter and stack[-1] == lane, "branch result")
            if op == 0x05:
                stack.pop()
                frames.append((outer, lane, 0x0B))
            else:
                base = outer
        else:
            raise ValueError(f"unsupported kernel opcode {op:#x}")
    need(not frames and split and not stack, "function result")
    return split


def parse(raw):
    need(type(raw) is bytes and len(raw) <= LIMIT, "Wasm input")
    r = Reader(raw)
    need(r.take(8) == b"\0asm\1\0\0\0", "Wasm header")
    sections = {}
    for tag in (1, 2, 3, 6, 7, 10):
        need(r.byte() == tag, "section order")
        sections[tag] = Reader(r.vector())
    r.done()
    imports = sections[2]
    need(imports.integer() == 7, "import count")
    for name, ty in zip(IMPORTS, (0, 0, 0, 0, 0, 1, 2), strict=True):
        need(
            imports.vector() == b"env"
            and imports.vector() == b"spx_" + name
            and imports.byte() == 0
            and imports.integer() == ty,
            "arithmetic import",
        )
    imports.done()
    declared = signatures(sections[1], sections[3])
    need(sections[6].data == bytes.fromhex("01 7f 01 41 00 0b"), "depth global")
    export = sections[7]
    need(
        export.integer() == 1
        and export.vector() == b"semaprax_main"
        and export.byte() == 0
        and export.integer() == 7 + len(declared),
        "entry export",
    )
    export.done()
    bodies = sections[10]
    need(bodies.integer() == len(declared) + 1, "body count")
    targets = [BINARY] * 5 + [UNARY, GUARD] + declared
    functions = []
    for params, result in declared:
        body = Reader(bodies.vector())
        locals_ = bytearray()
        for _ in range(body.integer()):
            need(body.integer() == 1, "local group")
            locals_.append(body.byte())
        need(
            locals_ and locals_[0] == result and all(t in NAMES for t in locals_),
            "locals",
        )
        need(body.take(len(PROLOGUE)) == PROLOGUE, "depth prologue")
        slot = leb(len(params))
        post = DECREMENT + b"\x20" + slot + b"\x0b"
        expression = body.data[body.pos :]
        need(expression.endswith(post), "depth epilogue")
        code = expression[: -len(post)]
        end, checks = validate_code(code, params, locals_, result, targets)
        functions.append(
            dict(
                params=list(map(NAMES.get, params)),
                ret=NAMES[result],
                locals=list(map(NAMES.get, locals_)),
                code=code[:end],
                checks=code[checks:],
            )
        )
    wrapper = Reader(bodies.vector())
    bodies.done()
    need(wrapper.take(6) == bytes.fromhex("00 41 00 24 00 10"), "entry reset")
    main = wrapper.integer() - 7
    need(0 <= main < len(declared) and declared[main] == MAIN, "entry target")
    need(wrapper.byte() == 0x0B, "entry end")
    wrapper.done()
    return functions, main


def decode(raw: bytes) -> list[dict]:
    """Module order, omitting the reset wrapper. Locals start with the result slot."""
    return parse(raw)[0]


def main_index(raw: bytes) -> int:
    """Zero-based function ordinal selected by the reset wrapper."""
    return parse(raw)[1]


RUN = """
import { webcrypto } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { instantiateBytes, semanticStatus } from './semaprax.mjs';
globalThis.crypto ??= webcrypto;
const { instance } = await instantiateBytes(readFileSync('app.wasm'));
let outcome;
try {
  const value = instance.exports.semaprax_main();
  if (typeof value !== 'bigint') throw Error('expected i64');
  outcome = {value: value.toString()};
} catch (error) {
  const status = semanticStatus(error);
  if (status === null) throw error;
  outcome = {status};
}
process.stdout.write(JSON.stringify(outcome));
"""


# What `src/wasm/live_entries.rs` adds to the template for every program: a bound
# on the text and bytes held at once. A Kernel-0 program holds none.
PAYLOAD_BOUND = [
    (
        b', "owned-byte-entry");\n',
        b"",
        b"  const maxLiveBytes = 67108864;\n  let liveBytes = 0;\n",
    ),
    (
        b"    if (entries.size >= maxLiveEntries) throw new Error("
        b'"SEMAPRAX owned Bytes live entry limit exceeded");\n',
        b"",
        b"    if (bytes.byteLength > maxLiveBytes - liveBytes) throw new Error("
        b'"SEMAPRAX owned Bytes live byte limit exceeded");\n',
    ),
    (
        b"      if (bytes.byteLength > 16777216 || entries.size >= maxLiveEntries ",
        b"",
        b"|| bytes.byteLength > maxLiveBytes - liveBytes ",
    ),
    (b"    entries.set(token, owned);\n", b"", b"    liveBytes += owned.byteLength;\n"),
    (
        b"      ",
        b"resolve(decoded);\n      entries.delete(decoded.token);\n",
        b"liveBytes -= resolve(decoded).byteLength;\n"
        b"      entries.delete(decoded.token);\n",
    ),
]


def expected_runtime(template, raw):
    """The runtime file the compiler writes beside the module `raw`."""
    for before, old, new in PAYLOAD_BOUND:
        need(template.count(before + old) == 1, "runtime marker")
        template = template.replace(before + old, before + new)
    return template.replace(
        b"__SEMAPRAX_OWNED_EXPORTS__", b"Object.freeze({})"
    ).replace(b"__SEMAPRAX_WASM_SHA256__", hashlib.sha256(raw).hexdigest().encode())


def runtime_bytes(module, raw):
    template = RUNTIME.read_bytes()
    need(
        hashlib.sha256(template).hexdigest() == RUNTIME_SHA256, "runtime template drift"
    )
    expected = expected_runtime(template, raw)
    path = module.with_name("semaprax.js")
    need(path.is_file() and not path.is_symlink(), "regular emitted runtime")
    with path.open("rb") as stream:
        emitted = stream.read(len(expected) + 1)
    need(emitted == expected, "emitted runtime drift")
    return emitted


def outcome(raw):
    row = json.loads(raw)
    need(
        type(row) is dict and json.dumps(row, separators=(",", ":")).encode() == raw,
        "Node JSON",
    )
    if row.keys() == {"value"}:
        value = row["value"]
        need(
            type(value) is str
            and str(int(value)) == value
            and -(1 << 63) <= int(value) < 1 << 63,
            "i64 result",
        )
    else:
        status = row.get("status")
        need(
            row.keys() == {"status"}
            and type(status) is dict
            and status.keys() == {"schema", "domain_id", "code"}
            and status["schema"] == "semaprax.status.v1"
            and type(status["code"]) is int
            and (
                (
                    status["domain_id"] == "semaprax.arithmetic.v1"
                    and 1 <= status["code"] <= 8
                )
                or (
                    status["domain_id"] == "semaprax.contract.v1"
                    and status["code"] in (1, 2)
                )
                or (
                    status["domain_id"] == "semaprax.runtime.v1" and status["code"] == 1
                )
            ),
            "unexpected semantic status",
        )
    return row


def observe(node: Path, work: Path, module: Path) -> dict:
    need(module.is_file() and not module.is_symlink(), "regular Wasm module")
    with module.open("rb") as stream:
        raw = stream.read(LIMIT + 1)
    decode(raw)
    emitted = runtime_bytes(module, raw)
    with tempfile.TemporaryDirectory(dir=work) as scratch:
        directory = Path(scratch)
        (directory / "app.wasm").write_bytes(raw)
        (directory / "semaprax.mjs").write_bytes(emitted)
        (directory / "run.mjs").write_text(RUN, encoding="utf-8")
        proc = subprocess.run(
            [node, "run.mjs"],
            cwd=directory,
            capture_output=True,
            timeout=60,
            env={
                "PATH": "/usr/bin:/bin",
                "LC_ALL": "C",
                "HOME": scratch,
                "TMPDIR": scratch,
            },
        )
        need(
            not proc.returncode and not proc.stderr,
            ("Node failure", proc.returncode, proc.stderr[:1000]),
        )
        return outcome(proc.stdout)
