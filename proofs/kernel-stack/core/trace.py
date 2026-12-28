"""Observe the unmodified Web package and a copy exposing only the depth global."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "trace.mjs"
sys.path.insert(0, str(HERE.parent))
import artifacts  # noqa: E402
from artifacts import need  # noqa: E402


def expose(raw):
    # Decode the entire pristine envelope before locating the export section.
    artifacts.decode(raw)
    return with_depth(raw)


def with_depth(raw):
    """Add the export `depth`. The caller has decoded the module."""
    reader = artifacts.Reader(raw)
    reader.take(8)
    for tag in (1, 2, 3, 6):
        need(reader.byte() == tag, "section order")
        reader.vector()
    need(reader.byte() == 7, "export section")
    prefix = raw[: reader.pos]
    exports = reader.vector()
    payload = b"\x02" + exports[1:] + b"\x05depth\x03\x00"
    return prefix + artifacts.leb(len(payload)) + payload + raw[reader.pos :]


def signed(text):
    need(type(text) is str and 0 < len(text) <= 20, "expected signed decimal")
    value = int(text)
    need(str(value) == text and -(1 << 63) <= value < 1 << 63, "i64 range or spelling")
    return value


def validate(raw):
    row = json.loads(raw)
    need(
        type(row) is dict and row.keys() == {"outcome", "depth", "events"},
        "trace fields",
    )
    need(json.dumps(row, separators=(",", ":")).encode() == raw, "trace JSON")
    result = artifacts.outcome(
        json.dumps(row["outcome"], separators=(",", ":")).encode()
    )
    depth, events = row["depth"], row["events"]
    need(type(depth) is int and 0 <= depth <= 257, "final depth")
    need(type(events) is list, "import events")
    for index, event in enumerate(events):
        need(type(event) is list and len(event) == 3, "import event")
        slot, args, value = event
        need(type(slot) is int and 0 <= slot <= 6, "import slot")
        need(type(args) is list and len(args) == (2 if slot < 5 else 1), "import arity")
        event[1] = [signed(arg) for arg in args]
        if value is None:
            need(index + 1 == len(events) and "status" in result, "nonterminal failure")
        else:
            need(slot != 6, "returning depth guard")
            event[2] = signed(value)
    if "value" in result:
        need(depth == 0, "successful depth")
    else:
        need(events and events[-1][2] is None, "missing failure event")
        slot, args, _ = events[-1]
        status = result["status"]
        if slot == 6:
            need(
                (args == [18] and depth == 257)
                if status["domain_id"] == "semaprax.runtime.v1"
                else status["domain_id"] == "semaprax.contract.v1"
                and args == [status["code"]]
                and 1 <= depth <= 256,
                "depth or contract refusal",
            )
        else:
            codes = ((1,), (2,), (3,), (4, 5), (6, 7), (8,))
            need(
                1 <= depth <= 256
                and status["domain_id"] == "semaprax.arithmetic.v1"
                and status["code"] in codes[slot],
                "arithmetic failure",
            )
    return row


def read_module(path):
    need(path.is_file() and not path.is_symlink(), "regular Wasm module")
    with path.open("rb") as stream:
        return stream.read(artifacts.LIMIT + 1)


def observe(node: Path, work: Path, module: Path) -> dict:
    raw = read_module(module)
    exposed = expose(raw)
    runtime = artifacts.runtime_bytes(module, raw)
    with tempfile.TemporaryDirectory(dir=work) as scratch:
        directory = Path(scratch)
        (directory / "app.wasm").write_bytes(raw)
        (directory / "exposed.wasm").write_bytes(exposed)
        (directory / "semaprax.mjs").write_bytes(runtime)
        (directory / SCRIPT.name).write_bytes(SCRIPT.read_bytes())
        proc = subprocess.run(
            [node, SCRIPT.name],
            cwd=directory,
            stdin=subprocess.DEVNULL,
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
            ("Node trace failure", proc.returncode, proc.stderr[:1000]),
        )
        need(len(proc.stdout) <= 8 * artifacts.LIMIT, "trace output limit")
    need(
        read_module(module) == raw and artifacts.runtime_bytes(module, raw) == runtime,
        "package drift",
    )
    return validate(proc.stdout)
