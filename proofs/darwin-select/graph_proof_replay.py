"""Prove fresh checked selection graphs against linked words in Lean."""

import argparse
import copy
import hashlib
import json
import platform
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import graph_reify as gr  # noqa: E402
import replay  # noqa: E402
import sequence_replay as seq  # noqa: E402


def strict_json(raw):
    def pairs(items):
        output = {}
        for k, value in items:
            gr.need(k not in output, "duplicate JSON key")
            output[k] = value
        return output

    return json.loads(raw, object_pairs_hook=pairs)


def controls(graph):
    root = next(n for n in graph["nodes"] if n.get("id") == "app.select")
    predicate = root["body"]["tail"]["condition"]
    modified = copy.deepcopy(graph)
    selected = next(n for n in modified["nodes"] if n.get("id") == "app.select")
    selected["body"]["tail"]["condition"]["op"] = "/"
    try:
        gr.reify(modified)
    except ValueError:
        pass
    else:
        raise ValueError("unsupported predicate was accepted")
    modified = copy.deepcopy(graph)
    selected = next(n for n in modified["nodes"] if n.get("id") == "app.select")
    selected["params"][1]["id"] = selected["params"][0]["id"]
    try:
        gr.reify(modified)
    except ValueError:
        pass
    else:
        raise ValueError("duplicate parameter identity accepted")
    gr.need(predicate["kind"] == "binary", "root predicate control")
    return {"unsupported_predicate": "refused", "duplicate_parameter": "refused"}


def generated(index, tree, words, point):
    gr.need(1 < len(words) <= 64 and words[-1] == 0xD65F03C0, "instruction bound")
    actual = ", ".join(f"0x{w:08x}" for w in words)
    statements = ", ".join(seq.descriptor(w) for w in words[:-1])
    correct, mutant = gr.lean(tree), gr.lean(gr.mutate(tree))
    x, y = point
    return f"""
namespace GraphProof
def ast{index} : GraphExpr.Expr := {correct}
def mutated{index} : GraphExpr.Expr := {mutant}
theorem case{index} (x y : BitVec 64) :
    Sequence.returned Sequence.archCond (Sequence.initial x y) [{actual}] =
      some (GraphExpr.evaluate ast{index} x y) := by
  have decoded : Sequence.decodeWords [{actual}] = some [{statements}] := by decide
  rw [Sequence.decoded_sequence_equivalence]
  simp [Sequence.returned, decoded, Sequence.execute, Sequence.step, Sequence.initial,
        Sequence.read, Sequence.write, Sequence.writable, Sequence.simpleCond,
        GraphExpr.evaluate, GraphExpr.compare, ast{index}] <;> bv_decide
example : GraphExpr.evaluate ast{index} (BitVec.ofNat 64 {x}) (BitVec.ofNat 64 {y}) !=
    GraphExpr.evaluate mutated{index} (BitVec.ofNat 64 {x}) (BitVec.ofNat 64 {y}) := by decide
#print axioms case{index}
end GraphProof
"""


def inventory_check(output, count):
    shared = (HERE / "Sequence.axioms").read_text()
    gr.need(output.startswith(shared), "shared axiom inventory drift")
    rest = output[len(shared) :]
    for i in range(count):
        pattern = rf"'GraphProof\.case{i}' (?:depends on axioms: \[(.*?)\]|does not depend on any axioms)\s*"
        found = re.match(pattern, rest, re.S)
        gr.need(found is not None, "generated theorem inventory missing")
        if found.group(1):
            axioms = [part.strip() for part in found.group(1).split(",")]
            for axiom in axioms:
                gr.need(
                    axiom in {"propext", "Classical.choice", "Quot.sound"}
                    or re.fullmatch(
                        r"(?:Sequence\.)?condition_equivalence\._native\.bv_decide\.ax_\d+_\d+",
                        axiom,
                    )
                    or re.fullmatch(
                        rf"(?:GraphProof\.)?case{i}\._native\.bv_decide\.ax_\d+_\d+",
                        axiom,
                    ),
                    "unexpected proof axiom: " + axiom,
                )
        rest = rest[found.end() :]
    gr.need(not rest.strip(), "unexpected Lean output")


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("helper", "clang", "lean", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--source", type=Path, action="append")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    sources = args.source or [HERE / "fixture-graph-parametric.spx"]
    gr.need(
        all(
            p.is_absolute()
            for p in (args.helper, args.clang, args.lean, args.scratch, *sources)
        )
        and (args.verify is None or args.verify.is_absolute())
        and 0 < len(sources) <= 8,
        "paths or count",
    )
    gr.need(
        platform.system() == "Darwin" and platform.machine() == "arm64",
        "requires Darwin arm64",
    )
    inputs = [
        args.helper,
        args.clang,
        args.lean,
        Path(sys.executable),
        Path("/usr/bin/nm"),
    ] + [
        HERE / name
        for name in (
            "graph_proof_replay.py",
            "graph_reify.py",
            "GraphExpr.lean",
            "Sequence.lean",
            "Sequence.axioms",
            "sequence_replay.py",
            "replay.py",
            "validator.py",
            "macho.py",
            "emit.rs",
            "driver.c",
        )
    ]
    before = [seq.filehash(p) for p in inputs]
    initial = [replay.digest(replay.read(p, 262144)) for p in sources]
    with tempfile.TemporaryDirectory(
        dir=args.scratch, prefix="select-graph-proof-"
    ) as temp:
        work = Path(temp)
        rows, assertions = [], []
        for i, source in enumerate(sources):
            directory = work / str(i)
            row = replay.one(args, directory, source)
            graph_raw = replay.read(directory / "graph.json", 8 << 20)
            gr.need(replay.digest(graph_raw) == row["graph_sha256"], "graph drift")
            graph = strict_json(graph_raw)
            tree = gr.reify(graph)
            point = gr.witness(tree)
            negative = controls(graph)
            words = [int(w, 16) for w in row["words"]]
            assertions.append(generated(i, tree, words, point))
            row["graph_ast_sha256"] = hashlib.sha256(gr.lean(tree).encode()).hexdigest()
            row["mutation"] = {
                "kind": "invert_root_condition",
                "x_u64": str(point[0]),
                "y_u64": str(point[1]),
                **negative,
            }
            rows.append(row)
        lean_src = (
            (HERE / "Sequence.lean").read_text()
            + "\n"
            + (HERE / "GraphExpr.lean").read_text()
            + "\n"
            + "\n".join(assertions)
        )
        lean_file = work / "GraphReplay.lean"
        lean_file.write_text(lean_src)
        version = seq.invoke(work, [str(args.lean), "--version"]).decode().strip()
        gr.need(version.startswith("Lean (version 4.34.0,"), "unexpected Lean version")
        inventory = seq.invoke(work, [str(args.lean), "-j1", str(lean_file)]).decode()
        inventory_check(inventory, len(rows))
    gr.need(
        before == [seq.filehash(p) for p in inputs]
        and initial == [row["source_sha256"] for row in rows]
        and initial == [replay.digest(replay.read(p, 262144)) for p in sources],
        "input drift",
    )
    result = {
        "schema": "semaprax.darwin-select-graph-proof.v1",
        "cases": rows,
        "lean": {
            "version": version,
            "axioms": inventory,
            "proof_sha256": hashlib.sha256(lean_src.encode()).hexdigest(),
        },
        "tools": {
            str(path.name): digest for path, digest in zip(inputs, before, strict=True)
        },
        "z3": gr.z3.get_full_version(),
    }
    output = (json.dumps(result, sort_keys=True, separators=(",", ":")) + "\n").encode()
    if args.verify:
        gr.need(replay.read(args.verify, 2 << 20) == output, "replay mismatch")
    sys.stdout.buffer.write(output)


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
        print(f"select graph proof refused: {error}", file=sys.stderr)
        sys.exit(2)
