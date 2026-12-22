"""Bind fresh scalar Wasm wrapper/helper bytes to Lean stack execution."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import z3

HERE = Path(__file__).resolve().parent
DARWIN = HERE.parent / "darwin-select"
sys.path[:0] = [str(HERE), str(DARWIN)]
import decoder as d  # noqa: E402
import graph_reify as gr  # noqa: E402
import replay  # noqa: E402


def bodies(raw):
    # This independent bounded extraction is cross-checked against the existing
    # complete envelope validation; Lean subsequently decodes both exact bodies.
    d.module(raw)
    reader = d.Reader(raw[8:])
    sections = {}
    for tag in (1, 2, 3, 6, 7, 10):
        d.need(reader.byte() == tag, "section order")
        sections[tag] = reader.take(reader.uleb())
    reader.done()
    code = d.Reader(sections[10])
    d.need(code.uleb() == 3, "code count")
    found = [code.take(code.uleb()) for _ in range(3)]
    code.done()
    return found[0], found[2]


def change_once(raw, old, new):
    d.need(len(old) == len(new) and raw.count(old) == 1, "ambiguous control")
    return raw.replace(old, new, 1)


def controls(helper, wrapper):
    return {
        "reset": ("wrapper", change_once(wrapper, b"\x41\x00\x24", b"\x41\x01\x24")),
        "global_index": ("wrapper", change_once(wrapper, b"\x24\x00", b"\x24\x01")),
        "call_index": ("wrapper", change_once(wrapper, b"\x10\x07", b"\x10\x08")),
        "guard_operator": (
            "helper",
            change_once(helper, b"\x41\x80\x02\x4b", b"\x41\x80\x02\x49"),
        ),
        "guard_threshold": (
            "helper",
            change_once(helper, b"\x41\x80\x02\x4b", b"\x41\x80\x01\x4b"),
        ),
        "guard_noncanonical": (
            "helper",
            change_once(helper, b"\x41\x80\x02\x4b", b"\x41\x80\x00\x4b"),
        ),
        "decrement": (
            "helper",
            change_once(helper, b"\x41\x01\x6b\x24", b"\x41\x01\x6a\x24"),
        ),
    }


def arr(raw):
    return "[" + ", ".join(str(x) for x in raw) + "]"


def theorem(index, helper, wrapper, body, tree, graph_tree, changed):
    expressions = []
    for _, (which, mutation) in changed.items():
        if which == "helper":
            expressions.append(
                f"example : Reachable.decodeHelper {arr(body)} {arr(mutation)} = none := by decide"
            )
        else:
            expressions.append(
                f"example : Reachable.decodeWrapper {arr(mutation)} = none := by decide"
            )
    wtree, gtree = d.lean(tree), gr.lean(graph_tree)
    checks = "\n".join(expressions)
    return f"""
namespace FreshReachable
def wasm{index} : WasmSelect.Expr := {wtree}
def graph{index} : GraphExpr.Expr := {gtree}
example : WasmSelect.encode wasm{index} = {arr(body)} := by decide
example : Reachable.decodeWrapper {arr(wrapper)} = some Reachable.reset := by decide
example : Reachable.decodeHelper {arr(body)} {arr(helper)} = some Reachable.helper := by decide
{checks}
theorem case{index} (x y : BitVec 64) (incoming : BitVec 32) :
  ∃ final, Reachable.runDecoded (WasmSelect.evaluate wasm{index}) x y incoming
      {arr(wrapper)} {arr(helper)} (WasmSelect.encode wasm{index}) = some final ∧
      final.depth = 0 ∧ final.stack = [.i64 (GraphExpr.evaluate graph{index} x y)] := by
  have same : WasmSelect.evaluate wasm{index} x y = GraphExpr.evaluate graph{index} x y := by
    simp [wasm{index}, graph{index}, WasmSelect.evaluate, WasmSelect.compare,
          GraphExpr.evaluate, GraphExpr.compare] <;> bv_decide
  obtain ⟨final, hr, hd, hs⟩ := Reachable.decoded_reset_call_returns
      (WasmSelect.evaluate wasm{index}) x y incoming {arr(wrapper)} {arr(helper)} (WasmSelect.encode wasm{index})
      (by decide) (by decide)
  exact ⟨final, hr, hd, by simpa [same] using hs⟩
#print axioms case{index}
end FreshReachable
"""


def inventory_check(text, count):
    shared = "'Reachable.reset_call_returns' depends on axioms: [propext, Quot.sound]\n'Reachable.decoded_reset_call_returns' depends on axioms: [propext, Quot.sound]\n"
    d.need(text.startswith(shared), "shared Lean axiom inventory")
    text = text[len(shared) :]
    for i in range(count):
        pattern = rf"'FreshReachable\.case{i}' (?:depends on axioms: \[(.*?)\]|does not depend on any axioms)\s*"
        match = re.match(pattern, text, re.S)
        d.need(match is not None, "missing Lean theorem inventory")
        if match.group(1):
            for axiom in (p.strip() for p in match.group(1).split(",")):
                d.need(
                    axiom in {"propext", "Classical.choice", "Quot.sound"}
                    or re.fullmatch(
                        rf"(?:FreshReachable\.)?case{i}\._native\.bv_decide\.ax_\d+_\d+",
                        axiom,
                    ),
                    "unexpected Lean axiom: " + axiom,
                )
        text = text[match.end() :]
    d.need(not text.strip(), "unexpected Lean output")


def one(args, directory, source, index):
    row, _ = replay.case(args, directory, source, index)
    graph = replay.strict_json(replay.read(directory / "graph.json", 8 << 20))
    graph_tree = gr.reify(graph)
    module = replay.read(directory / "web" / "app.wasm", 1 << 20)
    d.need(replay.sha(module) == row["module_sha256"], "module drift")
    helper, wrapper = bodies(module)
    body = d.module(module)
    tree = d.expression(body)
    d.need(d.encode(tree) == body and row["body_hex"] == body.hex(), "expression drift")
    changed = controls(helper, wrapper)
    # Add only a second export to test copies, leaving section 10 untouched.
    export = b"\x01" + d.string(d.EXPORT) + b"\x00\x09"
    extended = b"\x02" + export[1:] + d.string(b"depth") + b"\x03\x00"
    old = b"\x07" + d.uleb_encode(len(export)) + export
    new = b"\x07" + d.uleb_encode(len(extended)) + extended
    d.need(module.count(old) == 1, "ambiguous export section")
    exposed = module.replace(old, new, 1)
    probes = {"original": exposed}
    for control in ("reset", "decrement", "guard_operator"):
        which, mutant = changed[control]
        original = wrapper if which == "wrapper" else helper
        probes[control] = change_once(exposed, original, mutant)
    for name, blob in probes.items():
        (directory / (name + ".wasm")).write_bytes(blob)
    script = "observe_depth.mjs"
    (directory / script).write_bytes(replay.read(HERE / script, 65536))
    observations = replay.strict_json(replay.command(directory, args.node, script))
    d.need(
        observations
        == {
            "incoming": [0, 1, 255, 256, 257, -1, -2147483648, 2147483647],
            "results": {"original": 0, "reset": 1, "decrement": 2, "guard_operator": 1},
        },
        "wrong depth observation",
    )
    row["reachable"] = {
        "helper_sha256": replay.sha(helper),
        "wrapper_sha256": replay.sha(wrapper),
        "instrumented_sha256": {k: replay.sha(v) for k, v in probes.items()},
        "depth_observations": observations,
        "node_guard_mutant": "spx_contract_fail(18)",
        "lean_refusal_controls": sorted(changed),
    }
    return row, theorem(index, helper, wrapper, body, tree, graph_tree, changed)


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
    with tempfile.TemporaryDirectory(dir=args.scratch, prefix="wasm-reachable-") as tmp:
        work = Path(tmp)
        rows, theorems = [], []
        for i, source in enumerate(sources):
            row, proof = one(args, work / str(i), source, i)
            rows.append(row)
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
        "schema": "semaprax.wasm-reachable.v1",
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
        print(f"wasm reachable refused: {error}", file=sys.stderr)
        sys.exit(2)
