"""Recheck module binaries and actual release branch instructions before timing."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from common import file_sha256, run_ok, sha256
from exprc_pair import CASES
from module_pair import compare
from native_elf import inspect_elf
from postfix_oracle import HEADER, validate
from process_proof import HERE, audit, lean_run, literal, require
from production_wasm import lean_ops
from release_report import report, records

PRELUDE = """import ModuleTarget
import HelperBranch
open X86 X86.Demo X86.User X86.User.Linux
set_option maxHeartbeats 32000000
set_option maxRecDepth 16384
"""
# (width, destination, processor operation, flag lemma, overflowing input)
LAYOUT = {
    "spx_rt_add": (3, "rsi", "(Demo.alu .add .rsi .rdx)", "add", 2**63 - 1),
    "spx_rt_mul": (4, "rax", "NativeISA.timesNine", "mul", 2**63 - 1),
    "spx_rt_sub": (3, "rsi", "(Demo.UnOp.neg.instr .rsi)", "neg", -(2**63)),
}


def branch_program(isa, release):
    helper = isa["helper"]
    body = inspect_elf(release)[helper][1]
    width, dst, instr, rule, overflow = LAYOUT[helper]
    code = [PRELUDE, f"def body : List Nat := {literal(body)}"]
    names = []

    def edge(name, left, right, value, taken):
        binder = "" if right is not None else " (other : U64)"
        arg = f"({right}#64)" if right is not None else "other"
        code.append(f"""theorem {name}{binder} : HelperBranch.Edge body {width} .{dst}
    ({left}#64) {arg} ({value}#64) {str(taken).lower()} :=
  HelperBranch.edge {instr} {340 - 13 - width} (by kernel_rfl) (by kernel_rfl)
    (by kernel_rfl) HelperBranch.{rule} (by kernel_rfl) (by kernel_rfl)
#print axioms {name}
""")
        names.append(name)

    for i, (start, end) in enumerate(
        zip(isa["values"][:-1], isa["values"][1:], strict=True)
    ):
        if rule == "add":
            edge(f"call{i}", isa["loads"][i + 1][3], start, end, True)
        else:
            edge(f"call{i}", start, None, end, True)
    wrap = 2**63 if rule != "mul" else (overflow * 9) % (2**64)
    edge("fallthrough", overflow, 1 if rule == "add" else None, wrap, False)
    require(len(names) == isa["applications"] + 1, "branch inventory")
    return "\n".join(code), names


def unit(expressions):
    text = "".join(f"    let v{i} = {expr};\n" for i, expr in enumerate(expressions))
    return HEADER + (text + f"    v{len(expressions) - 1}\n}}\n").encode()


def controls():
    return {
        "empty": b"",
        "forward": unit(["9", "v0 + v1"]),
        "digit": unit(["10"]),
        "length": unit(["1"] * 32),
        "drift": unit(["1"]) + b" ",
        "overflow": unit(["9"] + [f"v{i} * v{i}" for i in range(5)] + ["0"]),
        "bad_utf8": b"\xff",
        "oversize": b"x" * 8193,
    }


def module_program(source, operations, answer, blob):
    return (
        PRELUDE
        + f"""def inputBytes : List Nat := {literal(source)}
def operations : List ProductionWasm.Op := {operations}
def imageBytes : List X86.Byte := {literal(blob)}
theorem produced : ModuleTarget.compile inputBytes operations = some imageBytes := by kernel_rfl
theorem printsModule : PrintsWhenRun (.ofList imageBytes) "{answer}\\n" :=
  (show s!"{{({answer} : Int)}}\\n" = "{answer}\\n" from by kernel_rfl) ▸
    ModuleTarget.artifact (result := ({answer} : Int)) produced (by kernel_rfl)
theorem changed : ModuleTarget.compile inputBytes operations ≠ some (imageBytes.set 0 0) := by
  rw [produced]
  decide +kernel
#print axioms produced
#print axioms printsModule
#print axioms changed
"""
    )


def check(lean, root, code, names):
    log = lean_run(lean, root, "Replay.lean", code)
    return {"proof": sha256(code.encode()), "axioms": audit(log, names)}


def compile_units(lean, root, modules):
    checks = controls()
    shared = unit(["9", "v0 * v0", "v1 + v1"])
    inputs = [*modules, shared, *checks.values()]
    args = [str(lean), "-j1", "--run", str(HERE / "ModuleDriver.lean")]
    paths = []
    for i, source in enumerate(inputs):
        path = f"unit{i}.spx"
        (root / path).write_bytes(source)
        paths.append(path)

    def invoke(*inputs):
        return subprocess.run(
            [*args, *inputs],
            cwd=root,
            env={"PATH": os.environ["PATH"], "LEAN_PATH": os.environ["LEAN_PATH"]},
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=90,
        )

    batch = invoke("batch", *paths)
    require(
        batch.returncode == 0 and not batch.stderr, (batch.stdout + batch.stderr)[:500]
    )
    lines = batch.stdout.splitlines()
    require(
        len(lines) == len(paths) and lines[-len(checks) :] == [b"none"] * len(checks),
        "refusal inventory",
    )
    images = [bytes(map(int, line.split(b","))) for line in lines[: -len(checks)]]
    raw = invoke(paths[0])
    require(
        (raw.returncode, raw.stdout, raw.stderr) == (0, images[0], b""), "binary driver"
    )
    invalid = invoke(paths[len(modules) + 1 + list(checks).index("overflow")])
    require(
        (invalid.returncode, invalid.stdout, invalid.stderr)
        == (2, b"", b"invalid module\n"),
        "overflow output",
    )
    proofs = {}
    for (name, source, answer), module, blob in zip(
        CASES, modules, images[:-1], strict=True
    ):
        proofs[name] = check(
            lean,
            root,
            module_program(module, lean_ops(validate(source, module)), answer, blob),
            ["produced", "printsModule", "changed"],
        )
    extra = images[-1]
    proofs["shared"] = check(
        lean,
        root,
        module_program(shared, "[.lit 9, .mul 0 0, .add 1 1]", 162, extra),
        ["produced", "printsModule", "changed"],
    )
    exe = root / "shared"
    exe.write_bytes(extra)
    exe.chmod(0o500)
    require(
        exe.read_bytes() == extra and run_ok([str(exe)], root, timeout=5) == b"162\n",
        "shared expression",
    )
    return images[:-1], proofs


def replay(spx, lean, exprc, root):
    observed, launches = records()
    stats = report(observed, launches)
    modules = [
        row["module_ascii"].encode("ascii") for row in observed["comparison"]["cases"]
    ]
    images, proofs = compile_units(lean, root, modules)
    branches = {}

    def branch(isa, release):
        branches[isa["name"]] = check(lean, root, *branch_program(isa, release))

    dest = root / "runs"
    dest.mkdir()
    evidence, timing = compare(spx, exprc, images, dest, check_branch=branch)
    require(
        set(branches) == {"depth", "multiplication", "token_limit"}, "helper coverage"
    )
    return {
        "schema": "semaprax.module-replay.v1",
        "comparison": evidence,
        "inputs": stats["totals"],
        "modules": proofs,
        "branches": branches,
        "rejections": list(controls()),
        "sources": {
            n: file_sha256(HERE / n)
            for n in (
                "ModuleTarget.lean",
                "ModuleDriver.lean",
                "HelperBranch.lean",
                "NativeISA.lean",
                "Packed.lean",
                "ProductionWasm.lean",
                "WasmRefinement.lean",
            )
        },
    }, timing


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        result, launches = replay(*(Path(p) for p in sys.argv[1:]), Path(work))
        for label, record in (("MODULE_TRACE", result), ("LAUNCH_TRACE", launches)):
            print(label, json.dumps(record, separators=(",", ":"), sort_keys=True))
