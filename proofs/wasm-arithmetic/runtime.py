"""Compare emitted scalar Wasm observations with unbounded Python arithmetic."""

from collections import Counter
import hashlib
import itertools
import json
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "observe.mjs"
RUNTIME = HERE.parents[1] / "src/wasm/browser_runtime.js"
RUNTIME_SHA256 = "60189d043cc976a759564ffa9433a29a53e018735cac23ef435f382e3bc57d8a"
MIN = -(1 << 63)
MAX = (1 << 63) - 1
BOUNDARIES = (MIN, MIN + 1, -7, -3, -1, 0, 1, 3, 7, MAX - 1, MAX)


class ArithmeticFault(Exception):
    """First checked failure, with the scalar ABI code."""


def checked(op, a, b=None):
    if op in ("div", "mod"):
        if b == 0:
            raise ArithmeticFault(4 if op == "div" else 6)
        if a == MIN and b == -1:
            raise ArithmeticFault(5 if op == "div" else 7)
        # Python // floors negative quotients. The source truncates toward zero.
        q = abs(a) // abs(b)
        if (a < 0) != (b < 0):
            q = -q
        return q if op == "div" else a - q * b
    if op == "add":
        value, code = a + b, 1
    elif op == "sub":
        value, code = a - b, 2
    elif op == "mul":
        value, code = a * b, 3
    elif op == "neg":
        value, code = -a, 8
    else:
        raise ValueError("unexpected arithmetic operator")
    if not MIN <= value <= MAX:
        raise ArithmeticFault(code)
    return value


def expected(tree, x, y):
    events = []

    def evaluate(expr):
        if expr == "x":
            return x
        if expr == "y":
            return y
        if not isinstance(expr, tuple) or not expr:
            raise ValueError("unexpected expression")
        op, *children = expr
        if len(children) != (1 if op == "neg" else 2):
            raise ValueError("unexpected arithmetic arity")
        args = [evaluate(child) for child in children]
        name = "spx_rem" if op == "mod" else "spx_" + op
        event = [name, *map(str, args)]
        events.append(event)
        value = checked(op, *args)
        event.append(str(value))
        return value

    row = {"inputs": [str(x), str(y)], "events": events}
    try:
        row["value"] = str(evaluate(tree))
    except ArithmeticFault as error:
        row["status"] = {
            "schema": "semaprax.status.v1",
            "domain_id": "semaprax.arithmetic.v1",
            "code": error.args[0],
        }
    return row


def probes(tree):
    rows = [expected(tree, x, y) for x, y in itertools.product(BOUNDARIES, repeat=2)]
    failure = next((r for r in rows if "status" in r), None)
    success = next((r for r in rows if "value" in r), None)
    if failure and success:
        # Cross the 256-frame ceiling before reusing this very same instance.
        rows.extend([failure] * 257)
        rows.append(success)
    return rows


def validate(rows, raw):
    # Compare canonical JSON lines byte-for-byte, including types and multiplicity.
    lines = raw.split(b"\n")
    if len(lines) != len(rows) + 1 or lines[-1]:
        raise ValueError("arithmetic trace length")
    failures = Counter()
    recoveries = 0
    for i, row in enumerate(rows):
        if lines[i] != json.dumps(row, separators=(",", ":")).encode():
            raise ValueError(
                f"arithmetic trace drift at call {i}, inputs {row['inputs']}"
            )
        if "status" in row:
            failures[str(row["status"]["code"])] += 1
        elif i and "status" in rows[i - 1]:
            recoveries += 1
    return {
        "calls": len(rows),
        "successes": len(rows) - sum(failures.values()),
        "failures": dict(failures),
        "recoveries": recoveries,
        "trace_sha256": hashlib.sha256(raw).hexdigest(),
    }


def scalar_runtime(template, wasm):
    # Mirror src/wasm.rs scalar_profile_runtime for this conversion-free grammar.
    if hashlib.sha256(template).hexdigest() != RUNTIME_SHA256:
        raise ValueError("browser runtime template drift")
    digest = hashlib.sha256(wasm).hexdigest().encode()
    return (
        template.replace(b"__SEMAPRAX_OWNED_EXPORTS__", b"Object.freeze({})")
        .replace(b"__SEMAPRAX_WASM_SHA256__", digest)
        .replace(
            b'const SPX_WASM_SHA256 = "' + digest + b'";',
            b'export const wasmSha256 = "' + digest + b'";\n'
            b"const SPX_WASM_SHA256 = wasmSha256;",
        )
        .replace(b"export const imports =", b"const imports =")
    )


def emitted_runtime(module):
    expected = scalar_runtime(RUNTIME.read_bytes(), module.read_bytes())
    path = module.with_name("semaprax.js")
    if path.is_symlink() or not path.is_file():
        raise ValueError("expected regular semaprax.js")
    with path.open("rb") as stream:
        emitted = stream.read(len(expected) + 1)
    if emitted != expected:
        raise ValueError("emitted scalar runtime drift")
    return emitted


def observe(node: Path, work: Path, module: Path, tree) -> dict:
    rows = probes(tree)
    emitted = emitted_runtime(module)
    with tempfile.TemporaryDirectory(dir=work) as scratch:
        directory = Path(scratch)
        # Use the verified compiler output verbatim, with Node’s ES module suffix.
        (directory / "semaprax.mjs").write_bytes(emitted)
        (directory / SCRIPT.name).write_bytes(SCRIPT.read_bytes())
        proc = subprocess.run(
            [node, SCRIPT.name, module.resolve()],
            input=json.dumps([row["inputs"] for row in rows]).encode(),
            cwd=directory,
            env={
                "PATH": "/usr/bin:/bin",
                "LC_ALL": "C",
                "HOME": scratch,
                "TMPDIR": scratch,
            },
            capture_output=True,
            timeout=60,
        )
        if proc.returncode or proc.stderr:
            raise ValueError(
                ("Node arithmetic probe failed", proc.returncode, proc.stderr[:1000])
            )
        result = validate(rows, proc.stdout)
        result["rendered_runtime_sha256"] = hashlib.sha256(emitted).hexdigest()
        return result
