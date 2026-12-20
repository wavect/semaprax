"""Check packed Linux output against the proved compiler before executing a pair."""

import hashlib
import json
from pathlib import Path
import sys
import tempfile

from common import dumps, file_sha256, sha256, strict_json
from independent_pair import cases
from independent_proof import build, controls, encode
from packed_metrics import compare
from portable_grammar import emit
from process_proof import HERE, UPSTREAM, audit, lean_run, literal, require

HEADER = """import Packed
open X86 X86.Demo X86.User X86.User.Linux Portable SourceCompiler
set_option maxHeartbeats 32000000
set_option maxRecDepth 16384
"""


def records():
    # Keep the entire earlier comparison as a prefix and fill in missing
    # widths. Powers of nine cover every output length from 2 through 17.
    result = cases()
    widths = {len(str(n)) + 1 for _, _, n in result}
    for power in range(1, 17):
        value = 9**power
        width = len(str(value)) + 1
        if width not in widths:
            result.append((f"width-{width}", b"9" + b"9*" * (power - 1), value))
            widths.add(width)
    require(widths == set(range(2, 18)), "output width drift")
    return result


def statement(i, source, images):
    a, b, c = images
    return f"""def src{i} : List Nat := {literal(source)}
def direct{i} : List X86.Byte := {literal(a)}
def folded{i} : List X86.Byte := {literal(b)}
def packed{i} : List X86.Byte := {literal(c)}
theorem checked{i} : ∃ t, parse src{i} = some t ∧ direct{i} = X86.Demo.executable t.expr ∧
    PrintsWhenRun (.ofList direct{i}) (line t) ∧
    PrintsWhenRun (.ofList folded{i}) (line t) ∧
    PrintsWhenRun (.ofList packed{i}) (line t) :=
  Packed.triple src{i} direct{i} folded{i} packed{i}
    (by kernel_rfl) (by kernel_rfl) (by kernel_rfl)
#print axioms checked{i}
"""


def prove(lean, root, inputs):
    digest = hashlib.sha256()
    source, (_, _, image) = inputs[0]
    # Header, first immediate, requested length, cursor increment, retry branch.
    offsets = (0, 189, len(image) - 70, len(image) - 26, len(image) - 17)
    code = (
        HEADER
        + f"def src : List Nat := {literal(source)}\ndef blob : List X86.Byte := {literal(image)}\n"
    )
    names = []
    for i, offset in enumerate(offsets):
        names.append(f"mutation{i}")
        code += f"""theorem mutation{i} : Packed.compileSource src ≠ some (blob.set {offset} {image[offset] ^ 1}) := by decide +kernel
#print axioms mutation{i}
"""
    audit_log = audit(lean_run(lean, root, "Mutations.lean", code), names)
    digest.update(dumps([sha256(code.encode()), audit_log]))
    for start in range(0, len(inputs), 10):
        group = inputs[start : start + 10]
        code = HEADER + "".join(
            statement(i, *item) for i, item in enumerate(group, start)
        )
        names = [f"checked{i}" for i in range(start, start + len(group))]
        log = lean_run(lean, root, "Triple.lean", code)
        digest.update(dumps([sha256(code.encode()), audit(log, names)]))
    return digest.hexdigest()


def replay(spx, lean, exprc, runner, root):
    prior = strict_json((HERE / "source-observations.json").read_bytes(), "compiler")
    require(
        file_sha256(spx) == prior["semaprax"] and file_sha256(lean) == prior["lean"],
        "compiler drift",
    )
    require(prior["upstream"] == UPSTREAM, "upstream revision")
    front = build(spx, root, "portable")
    stages = [build(spx, root, name) for name in ("elf", "folded", "packed")]
    for stage in stages:
        controls(stage, root)
    inventory = records()
    inputs = []
    for name, source, value in inventory:
        plan = emit(front, source.decode("ascii"))
        images = tuple(encode(stage, plan, root) for stage in stages)
        require(images[2] != images[0], f"unexpected direct fallback {name}")
        inputs.append((source, images))
    transcript = prove(lean, root, inputs)
    print("All three images checked for every input", file=sys.stderr, flush=True)
    direct, folded, packed = map(
        list, zip(*(images for _, images in inputs), strict=True)
    )
    metrics, timings = compare(exprc, runner, inventory, direct, folded, packed, root)
    return {
        "schema": "semaprax.packed-linux.v1",
        "upstream": UPSTREAM,
        "compiler": file_sha256(spx),
        "lean": file_sha256(lean),
        "sources": {
            name: file_sha256(HERE / name)
            for name in [*prior["sources"], "Packed.lean", "packed.spx"]
        },
        "proof_transcript": transcript,
        "metrics": metrics,
    }, timings


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        result, observations = replay(
            *(Path(path) for path in sys.argv[1:]), Path(work)
        )
        for label, record in [
            ("RESULT", result),
            ("DIRECT", observations["direct"]),
            ("FOLDED", observations["folded"]),
        ]:
            data = json.dumps(record, separators=(",", ":"), sort_keys=True)
            for i in range(0, len(data), 4096):
                print(f"PACKED_{label} {i} {data[i : i + 4096]}")
