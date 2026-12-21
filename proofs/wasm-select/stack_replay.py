"""Replay actual selector bytecode through an independent Lean operand stack."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import z3

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import reachable_replay as reach  # noqa: E402
from reachable_replay import DARWIN, arr, d, replay  # noqa: E402


def controls():
    # Keep the outer helper unchanged. Include malformed bytes in an untaken
    # arm to require eager decoding, and well-framed programs with bad stacks.
    branch = bytes.fromhex("2000200051047e")
    return {
        "decode": {
            "unknown_opcode": b"\xff",
            "wrong_local": b"\x20\x02",
            "truncated_local": b"\x20",
            "negative_constant": b"\x42\x7f",
            "overlong_constant": b"\x42\x80\x00",
            "wrong_block_type": branch[:-1] + bytes.fromhex("7f20000520010b"),
            "missing_else": branch + bytes.fromhex("20000b"),
            "missing_end": branch + bytes.fromhex("2000052001"),
            "unknown_untaken": branch + bytes.fromhex("200005ff0b"),
            "extra_end": bytes.fromhex("20000b"),
        },
        "execute": {
            "underflow": bytes.fromhex("200051"),
            "wrong_condition": bytes.fromhex("2000047e20000520010b"),
            "wrong_result_type": bytes.fromhex("2000200151"),
            "extra_result": bytes.fromhex("20002001"),
            "empty_arm": branch + bytes.fromhex("0520010b"),
            "extra_arm_result": branch + bytes.fromhex("200020000520010b"),
        },
    }


def stack_theorem(index, helper, wrapper, witness, tree):
    w = arr(wrapper)
    original = arr(helper)
    changed = helper[:24] + d.encode(d.mutate(tree)) + helper[-12:]
    wrong = arr(changed)
    checks = []
    for stage, variants in controls().items():
        for name, body in variants.items():
            raw = arr(helper[:24] + body + helper[-12:])
            if stage == "decode":
                test = f"SelectorStack.decode {w} {raw} = none"
            else:
                test = (
                    f"(SelectorStack.decode {w} {raw}).isSome = true ∧ "
                    f"(SelectorStack.run {w} {raw} 0 0 0).isNone = true"
                )
            checks.append(f"-- {name}\nexample : {test} := by decide")
    cases = "\n".join(checks)
    x, y = witness["x_u64"], witness["y_u64"]
    observed, mutated = (
        int(witness["node_" + key]) % (1 << 64) for key in ("original", "mutant")
    )
    return f"""
namespace FreshStack
open FreshReachable
open Reachable (reset entry exit)
{cases}
example : SelectorStack.decode {w} {original} =
    some ⟨reset, entry, SelectorStack.lower wasm{index} .done, exit⟩ := by decide
theorem case{index} (x y : BitVec 64) (depth : BitVec 32) :
    SelectorStack.run {w} {original} x y depth =
      some ⟨[.i64 (GraphExpr.evaluate graph{index} x y)], 0, x, y, 0⟩ := by
  have same : WasmSelect.evaluate wasm{index} x y = GraphExpr.evaluate graph{index} x y := by
    simp [wasm{index}, graph{index}, WasmSelect.evaluate, WasmSelect.compare,
          GraphExpr.evaluate, GraphExpr.compare] <;> bv_decide
  rw [SelectorStack.returns _ _ wasm{index} _ _ _ (by decide), same]
#print axioms case{index}

-- Concrete witness results must agree with the signed i64 values observed
-- by Node, including on the changed bytes. Compare bit patterns in Lean.
example : SelectorStack.result {w} {original} {x} {y} = some {observed} ∧
          SelectorStack.result {w} {wrong} {x} {y} = some {mutated} ∧
          GraphExpr.evaluate graph{index} {x} {y} = {observed} ∧
          ({observed} : BitVec 64) ≠ {mutated} := by decide
end FreshStack
"""


def one(args, directory, source, index):
    row, envelope_proof = reach.one(args, directory, source, index)
    module = replay.read(directory / "web" / "app.wasm", 1 << 20)
    d.need(replay.sha(module) == row["module_sha256"], "module drift")
    helper, wrapper = reach.bodies(module)
    body = d.module(module)
    tree = d.expression(body)
    flipped = d.encode(d.mutate(tree))
    mutant = reach.change_once(module, body, flipped)
    altered, export = reach.bodies(mutant)
    d.need(
        replay.sha(mutant) == row["mutation"]["module_sha256"]
        and export == wrapper
        and altered == helper[:24] + flipped + helper[-12:],
        "mutation drift",
    )
    row["stack"] = {
        "mutated_helper_sha256": replay.sha(altered),
        "controls": {
            k: {name: v.hex() for name, v in variants.items()}
            for k, variants in controls().items()
        },
    }
    return (
        row,
        envelope_proof,
        stack_theorem(index, helper, wrapper, row["mutation"], tree),
    )


def inventory_check(text, count):
    head, sep, tail = text.partition("'FreshStack.case0'")
    reach.inventory_check(head, count)
    text = sep + tail
    for i in range(count):
        match = re.match(
            rf"'FreshStack\.case{i}' (?:depends on axioms: \[(.*?)\]|does not depend on any axioms)\s*",
            text,
            re.S,
        )
        d.need(match is not None, "missing stack theorem inventory")
        if match.group(1):
            for name in (p.strip() for p in match.group(1).split(",")):
                d.need(
                    name in {"propext", "Classical.choice", "Quot.sound"}
                    or re.fullmatch(
                        rf"(?:FreshStack\.)?case{i}\._native\.bv_decide\.ax_\d+_\d+",
                        name,
                    ),
                    "unexpected Lean axiom: " + name,
                )
        text = text[match.end() :]
    d.need(not text.strip(), "unexpected Lean output")


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "helper", "lean", "node", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--source", type=Path, action="append")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    sources = args.source or [DARWIN / "fixture-graph-parametric.spx"] + [
        DARWIN / "fixtures" / (x + ".spx") for x in ("min", "max", "choose", "bucket")
    ]
    d.need(
        all(
            p.is_absolute()
            for p in (
                args.compiler,
                args.helper,
                args.lean,
                args.node,
                args.scratch,
                *sources,
            )
        )
        and (args.verify is None or args.verify.is_absolute())
        and 0 < len(sources) <= 8,
        "paths or source count",
    )
    files = (
        [args.compiler, args.helper, args.lean, args.node, Path(sys.executable)]
        + [
            HERE / p
            for p in (
                "stack_replay.py",
                "Stack.lean",
                "reachable_replay.py",
                "Reachable.lean",
                "replay.py",
                "decoder.py",
                "WasmExpr.lean",
                "observe.mjs",
                "observe_depth.mjs",
            )
        ]
        + [DARWIN / p for p in ("GraphExpr.lean", "graph_reify.py", "emit.rs")]
    )
    reference = HERE / "receipt.json"
    if not args.source:
        files.append(reference)
    pins = [replay.filehash(p) for p in files]
    source_hashes = [replay.sha(replay.read(p, 262144)) for p in sources]
    with tempfile.TemporaryDirectory(dir=args.scratch, prefix="wasm-stack-") as tmp:
        work = Path(tmp)
        rows, envelope, theorems = [], [], []
        for i, source in enumerate(sources):
            row, prior, proof = one(args, work / str(i), source, i)
            rows.append(row)
            envelope.append(prior)
            theorems.append(proof)
        if not args.source:
            baseline = replay.strict_json(replay.read(reference, 2 << 20))
            keys = ("source_sha256", "graph_sha256", "graph_ast_sha256")

            def identities(cases):
                return sorted(tuple(case[key] for key in keys) for case in cases)

            d.need(identities(rows) == identities(baseline["cases"]), "corpus mismatch")
        lean_src = (
            replay.read(HERE / "Reachable.lean", 262144).decode()
            + "\n"
            + replay.read(DARWIN / "GraphExpr.lean", 262144).decode()
            + "\n"
            + replay.read(HERE / "WasmExpr.lean", 262144).decode()
            + "\n"
            + replay.read(HERE / "Stack.lean", 262144).decode()
            + "\n"
            + "\n".join(envelope)
            + "\n"
            + "\n".join(theorems)
        )
        (work / "Proof.lean").write_text(lean_src)
        version = replay.command(work, args.lean, "--version").decode().strip()
        d.need(version.startswith("Lean (version 4.34.0,"), "unexpected Lean")
        inventory = replay.command(work, args.lean, "-j1", "Proof.lean").decode()
        inventory_check(inventory, len(rows))
    d.need(
        pins == [replay.filehash(p) for p in files]
        and source_hashes == [replay.sha(replay.read(p, 262144)) for p in sources]
        and source_hashes == [r["source_sha256"] for r in rows],
        "input drift",
    )
    result = {
        "schema": "semaprax.wasm-selector-stack.v1",
        "z3": z3.get_full_version(),
        "cases": rows,
        "lean": {
            "version": version,
            "axioms": inventory,
            "proof_sha256": replay.sha(lean_src.encode()),
        },
        "tools": {
            f"{i}:{p.name}": h for i, (p, h) in enumerate(zip(files, pins, strict=True))
        },
    }
    wire = (json.dumps(result, sort_keys=True, separators=(",", ":")) + "\n").encode()
    if args.verify:
        d.need(replay.read(args.verify, 2 << 20) == wire, "receipt mismatch")
    sys.stdout.buffer.write(wire)


if __name__ == "__main__":
    try:
        main()
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(f"wasm selector stack refused: {error}", file=sys.stderr)
        sys.exit(2)
