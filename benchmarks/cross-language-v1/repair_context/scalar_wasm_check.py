"""Read-only translation validation for the canonical production scalar fragment."""

import argparse
import os
from pathlib import Path
import tempfile

from common import CheckedFailure, dumps, file_sha256, sha256
from process_proof import HERE, audit, lean_run
from production_wasm import (
    MAX_MODULE,
    Refusal,
    expected_envelope,
    lean_ops,
    require,
    sections,
)

MODELS = {
    "ProductionWasm": [],
    "WasmRefinement": [
        f"ProductionWasm.{name}"
        for name in (
            "one",
            "sequence",
            "encoded",
            "translated",
            "stickyFailure",
            "badReference",
        )
    ],
}
ENTER = bytes.fromhex("230041016a240023004180024b044041121006000b")
EXIT = bytes.fromhex("230041016b240020000b")


def witness(body):
    """Propose an operation list. Lean independently checks both byte projections."""
    require(0 < len(body) <= 512 and 2 <= body[0] <= 32, "declarations")
    count = body[0] - 1
    prefix = bytes([count + 1]) + b"\x01\x7e" * (count + 1) + ENTER
    require(body.startswith(prefix), "preamble")
    tail = body[len(prefix) :]
    rows = []
    for slot in range(1, count + 1):
        if len(tail) >= 4 and tail[0] == 66 and tail[1] < 10 and tail[2] == 33:
            token, args, size = str(tail[1]), [], 4
        else:
            require(len(tail) >= 8 and tail[2] == 32 and tail[4] == 16, "binary")
            if tail[:2] == b"\x42\x00":
                require(tail[5] == 1, "negation")
                token, args = "~", [tail[3] - 1]
            else:
                require(tail[0] == 32 and tail[5] < 3, "import")
                token, args = "+-*"[tail[5]], [tail[1] - 1, tail[3] - 1]
            size = 8
        require(all(0 <= i < len(rows) for i in args), "forward_reference")
        require(tail[size - 2 : size] == bytes([33, slot]), "destination")
        rows.append({"token": token, "inputs": args})
        tail = tail[size:]
    require(tail == bytes([32, count, 33, 0]) + EXIT, "return")
    return rows


def statement(module, body):
    require(0 < len(module) <= 8192, "module_size")
    ops = lean_ops(witness(body))
    return f"""set_option maxHeartbeats 32000000
set_option maxRecDepth 16384
def ops : List ProductionWasm.Op := {ops}
def src : List Nat := {list(module)}
def wasm : List Nat := {list(body)}
theorem input : ProductionWasm.render ops = src := by rfl
theorem wasmCorrect : ProductionWasm.machine wasm = ProductionWasm.meaning src ops input :=
  ProductionWasm.translated ops src wasm input (by decide +kernel)
    (by decide +kernel) (by decide +kernel) (by decide +kernel)
theorem badWasm : ProductionWasm.machine (wasm.set 0 0) = none := by decide +kernel
"""


def compile_models(lean, root, models=MODELS):
    receipt = {}
    for name, inventory in models.items():
        source = (HERE / f"{name}.lean").read_text()
        log = lean_run(lean, root, f"{name}.lean", source, f"{name}.olean")
        receipt[name] = {
            "sha256": sha256(source.encode()),
            "axioms": audit(log, inventory),
        }
    return receipt


def check(lean, root, module, blob):
    body = expected_envelope(sections(blob))
    program = "import WasmRefinement\n" + statement(module, body)
    inventory = ("input", "wasmCorrect", "badWasm")
    program += "".join(f"#print axioms {n}\n" for n in inventory)
    axioms = audit(lean_run(lean, root, "ScalarCheck.lean", program), inventory)
    return {
        "schema": "semaprax.scalar-wasm-refinement.v1",
        "source": sha256(module),
        "wasm": sha256(blob),
        "body": sha256(body),
        "obligations": sha256(program.encode()),
        "operations": body[0] - 1,
        "axioms": axioms,
    }


def read(path, limit):
    require(path.is_file(), "regular_file")
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    require(len(data) <= limit, "file_size")
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lean", type=Path)
    parser.add_argument("source", type=Path)
    parser.add_argument("wasm", type=Path)
    args = parser.parse_args()
    os.environ["LEAN_PATH"] = "."
    lean = args.lean.absolute()
    try:
        module, blob = read(args.source, 8192), read(args.wasm, MAX_MODULE)
        expected_envelope(sections(blob))
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            models = compile_models(lean, root)
            result = check(lean, root, module, blob)
            result.update(models=models, lean=file_sha256(lean))
        print(dumps(result).decode(), end="")
    except (Refusal, CheckedFailure, OSError) as exc:
        parser.exit(1, f"validation refused: {exc}\n")


if __name__ == "__main__":
    main()
