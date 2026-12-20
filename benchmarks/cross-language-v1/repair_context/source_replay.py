"""Bind executable source compilation to both SEMAPRAX encoders before Linux launch."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from common import dumps, file_sha256, sha256, strict_json
from independent_pair import cases
from independent_proof import build, controls, encode
from optimized_pair import compare
from launch_pairs import measure
from portable_grammar import check_corpus, emit
from postfix_grammar import corpus
from process_proof import HERE, UPSTREAM, audit, lean_run, literal, require

HEADER = """import SourceCompiler
open X86 X86.Demo X86.User X86.User.Linux Portable SourceCompiler
set_option maxHeartbeats 32000000
set_option maxRecDepth 16384
"""


def render(data):
    return b",".join(str(b).encode("ascii") for b in data)


def execute_definition(lean, root, inputs):
    """Compare exact driver output, including one refusal per invalid source."""
    driver = HERE / "SourceDriver.lean"

    def invoke(*args):
        return subprocess.run(
            [str(lean), "-j1", "--run", str(driver), *args],
            cwd=root,
            env={"PATH": os.environ["PATH"], "LEAN_PATH": os.environ["LEAN_PATH"]},
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=180,
        )

    path = root / "probe.post"
    source, pair = inputs[0]
    for mode, image in zip(("direct", "optimized"), pair, strict=True):
        path.write_bytes(source)
        result = invoke(mode, path.name)
        require(
            (result.returncode, result.stdout, result.stderr) == (0, image, b""),
            "raw ELF drift",
        )
        path.write_bytes(b"1" + b" " * 128)
        result = invoke(mode, path.name)
        require(
            (result.returncode, result.stdout, result.stderr)
            == (2, b"", b"invalid expression\n"),
            "oversized source accepted",
        )
    receipt = hashlib.sha256()
    for start in range(0, len(inputs), 400):
        args, expected = [], bytearray()
        for i, (source, images) in enumerate(inputs[start : start + 400]):
            path = root / f"source-{i}"
            path.write_bytes(source)
            args.append(path.name)
            expected.extend(
                b"- -\n"
                if images is None
                else render(images[0]) + b" " + render(images[1]) + b"\n"
            )
        result = invoke("batch", *args)
        require(
            result.returncode == 0 and not result.stderr,
            f"driver failed {result.stderr[:256]!r} {result.stdout[:256]!r}",
        )
        require(
            result.stdout == expected, f"source compiler disagreement at batch {start}"
        )
        receipt.update(result.stdout)
    return receipt.hexdigest()


def obligation(i, source, images):
    text = f"def src{i} : List Nat := {literal(source)}\n"
    if images is None:
        return (
            text
            + f"""theorem checked{i} : parse src{i} = none := by kernel_rfl
#print axioms checked{i}
"""
        )
    direct, folded = images
    return (
        text
        + f"""def direct{i} : List X86.Byte := {literal(direct)}
def fast{i} : List X86.Byte := {literal(folded)}
theorem checked{i} :
    compileSource false src{i} = some direct{i} ∧
    compileSource true src{i} = some fast{i} ∧
    (∃ t, parse src{i} = some t ∧ direct{i} = X86.Demo.executable t.expr ∧
      PrintsWhenRun (.ofList direct{i}) (line t) ∧ PrintsWhenRun (.ofList fast{i}) (line t)) := by
  have d : compileSource false src{i} = some direct{i} := by kernel_rfl
  have f : compileSource true src{i} = some fast{i} := by kernel_rfl
  exact ⟨d, f, SourceCompiler.paired _ _ _ d f⟩
#print axioms checked{i}
"""
    )


def prove(lean, root, inputs):
    transcript = hashlib.sha256()
    start = 0
    while start < len(inputs):
        count = 80 if inputs[start][1] is None else 12
        chunk = inputs[start : start + count]
        program = HEADER + "".join(
            obligation(i, *item) for i, item in enumerate(chunk, start)
        )
        names = [f"checked{i}" for i in range(start, start + len(chunk))]
        log = lean_run(lean, root, "Proof.lean", program)
        transcript.update(dumps([sha256(program.encode()), audit(log, names)]))
        start += len(chunk)
    source, (direct, folded) = inputs[0]
    program = (
        HEADER
        + f"""def sample : List Nat := {literal(source)}
def direct : List X86.Byte := {literal(direct)}
def fast : List X86.Byte := {literal(folded)}
theorem badDirect : compileSource false sample ≠ some (direct.set 0 0) := by decide +kernel
theorem badFast : compileSource true sample ≠ some (fast.set 189 0) := by decide +kernel
theorem badSource : compileSource true (sample.set 0 51) ≠ some fast := by decide +kernel
theorem badMode : compileSource false sample ≠ some fast := by decide +kernel
#print axioms badDirect
#print axioms badFast
#print axioms badSource
#print axioms badMode
"""
    )
    controls = ["badDirect", "badFast", "badSource", "badMode"]
    audit_log = audit(lean_run(lean, root, "Mutation.lean", program), controls)
    transcript.update(dumps([sha256(program.encode()), audit_log]))
    return transcript.hexdigest()


def replay(spx, lean, exprc, runner, root):
    known = strict_json((HERE / "folded-observations.json").read_bytes(), "folded")
    require(file_sha256(spx) == known["compiler"], "compiler changed")
    front, direct, folded = (
        build(spx, root, name) for name in ("portable", "elf", "folded")
    )
    controls(direct, root)
    controls(folded, root)
    grammar = check_corpus(front, root)
    records = cases()
    accepted = {source for _, source, _ in records}
    inputs = []
    for _, source, _ in records:
        plan = emit(front, source.decode("ascii"))
        inputs.append(
            (source, (encode(direct, plan, root), encode(folded, plan, root)))
        )
    refused = [(source, None) for source in corpus() if source not in accepted]
    require(
        len(accepted) == len(inputs) == 363 and len(refused) == grammar["refused"],
        "inventory",
    )
    all_inputs = inputs + refused
    driver = execute_definition(lean, root, all_inputs)
    print("Both driver modes match all inputs", file=sys.stderr, flush=True)
    transcript = prove(lean, root, all_inputs)
    print("Kernel checked both images and rejections", file=sys.stderr, flush=True)
    result = compare(
        exprc,
        runner,
        records,
        [item[0] for _, item in inputs],
        [item[1] for _, item in inputs],
        root,
    )
    timing = measure(records, inputs, root, result)
    print(
        "LAUNCH_TRACE " + json.dumps(timing, sort_keys=True, separators=(",", ":")),
        file=sys.stderr,
    )
    return {
        "schema": "semaprax.source-compiler.v1",
        "upstream": UPSTREAM,
        "semaprax": file_sha256(spx),
        "lean": file_sha256(lean),
        "sources": {
            name: file_sha256(HERE / name)
            for name in (
                "Portable.lean",
                "Independent.lean",
                "Folded.lean",
                "SourceCompiler.lean",
                "SourceDriver.lean",
                "portable.spx",
                "elf.spx",
                "folded.spx",
            )
        },
        "grammar": grammar,
        "accepted": len(inputs),
        "refused": len(refused),
        "driver": driver,
        "proof_transcript": transcript,
        "comparison": result,
    }


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        result = replay(*(Path(path) for path in sys.argv[1:]), Path(work))
        print(dumps(result).decode(), end="")
