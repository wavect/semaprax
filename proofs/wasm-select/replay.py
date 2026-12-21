"""Validate fresh scalar Wasm selection exports against checked graph semantics."""

import argparse
import hashlib
import itertools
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

BOUNDARIES = (-(1 << 63), -1, 0, 9, 10, 19, 20, (1 << 63) - 1)


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def filehash(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def read(path, limit):
    d.need(path.is_file() and not path.is_symlink(), "regular input file")
    with path.open("rb") as stream:
        raw = stream.read(limit + 1)
    d.need(0 < len(raw) <= limit, "input size")
    return raw


def command(work, *argv):
    env = {
        "PATH": "/usr/bin:/bin",
        "LC_ALL": "C",
        "HOME": str(work),
        "TMPDIR": str(work),
    }
    proc = subprocess.run(argv, cwd=work, env=env, capture_output=True, timeout=180)
    d.need(
        proc.returncode == 0 and not proc.stderr and len(proc.stdout) <= 8 << 20,
        (str(argv[0]), proc.returncode, proc.stderr[:1000], proc.stdout[:300]),
    )
    return proc.stdout


def strict_json(raw):
    def pairs(items):
        output = {}
        for k, value in items:
            d.need(k not in output, "duplicate JSON key")
            output[k] = value
        return output

    return json.loads(raw, object_pairs_hook=pairs)


def mutation(graph_tree, wasm_tree):
    x, y = z3.BitVecs("wasm_control_x wasm_control_y", 64)
    changed = d.mutate(wasm_tree)
    solver = z3.SolverFor("QF_BV")
    solver.set(timeout=10000)
    solver.add(d.symbolic(changed, x, y) != gr.expression(graph_tree, x, y))
    d.need(solver.check() == z3.sat, "mutation did not produce counterexample")
    model = solver.model()
    return changed, tuple(
        model.eval(p, model_completion=True).as_long() for p in (x, y)
    )


def theorem(index, source_tree, wasm_tree, body, mutant, point):
    byte_list = ", ".join(str(b) for b in body)
    x, y = point
    return f"""
namespace WasmProof
def graph{index} : GraphExpr.Expr := {gr.lean(source_tree)}
def wasm{index} : WasmSelect.Expr := {d.lean(wasm_tree)}
def mutant{index} : WasmSelect.Expr := {d.lean(mutant)}
example : WasmSelect.encode wasm{index} = [{byte_list}] := by decide
theorem case{index} (x y : BitVec 64) :
  WasmSelect.invoke wasm{index} x y = some (GraphExpr.evaluate graph{index} x y) := by
  rw [WasmSelect.invoke_result]
  simp [wasm{index}, graph{index}, WasmSelect.evaluate, WasmSelect.compare,
        GraphExpr.evaluate, GraphExpr.compare] <;> bv_decide
example : WasmSelect.evaluate mutant{index} (BitVec.ofNat 64 {x}) (BitVec.ofNat 64 {y}) !=
  GraphExpr.evaluate graph{index} (BitVec.ofNat 64 {x}) (BitVec.ofNat 64 {y}) := by decide
#print axioms case{index}
end WasmProof
"""


def inventory_check(output, count):
    rest = output
    for i in range(count):
        pattern = rf"'WasmProof\.case{i}' (?:depends on axioms: \[(.*?)\]|does not depend on any axioms)\s*"
        found = re.match(pattern, rest, re.S)
        d.need(found is not None, "missing Lean axiom inventory")
        if found.group(1):
            for axiom in (part.strip() for part in found.group(1).split(",")):
                d.need(
                    axiom in {"propext", "Classical.choice", "Quot.sound"}
                    or re.fullmatch(
                        rf"(?:WasmProof\.)?case{i}\._native\.bv_decide\.ax_\d+_\d+",
                        axiom,
                    ),
                    "unexpected Lean axiom: " + axiom,
                )
        rest = rest[found.end() :]
    d.need(not rest.strip(), "unexpected Lean output")


def case(args, work, source, index):
    work.mkdir()
    src = read(source, 262144)
    (work / "source.spx").write_bytes(src)
    command(work, args.helper)
    graph_raw = read(work / "graph.json", 8 << 20)
    graph = strict_json(graph_raw)
    cli_graph = command(work, args.compiler, "graph", "source.spx")
    d.need(strict_json(cli_graph) == graph, "CLI and helper graph drift")
    graph_tree = gr.reify(graph)
    command(
        work,
        args.compiler,
        "build",
        "source.spx",
        "--target",
        "wasm",
        "--export",
        "app.select",
        "-o",
        "web",
    )
    package = work / "web"
    manifest_raw = read(package / "semaprax.scalar-exports.json", 1 << 20)
    manifest = strict_json(manifest_raw)
    module = read(package / "app.wasm", 1 << 20)
    abi = {
        "schema": "semaprax.wasm-scalar.v1",
        "functions": [
            {
                "stable_id": "app.select",
                "wasm_export": d.EXPORT.decode(),
                "parameters": ["i64", "i64"],
                "result": "i64",
            }
        ],
    }
    d.need(
        manifest["schema"] == "semaprax.web.v4"
        and manifest["graph_revision"] == graph["revision"]
        and manifest["scalar_abi"] == abi
        and not manifest["capabilities"]
        and any(
            x["path"] == "app.wasm" and x["sha256"] == sha(module)
            for x in manifest["artifacts"]
        ),
        "manifest binding",
    )
    body = d.module(module)
    tree = d.expression(body)
    d.need(d.encode(tree) == body, "expression encoding")
    mutant, point = mutation(graph_tree, tree)
    changed = d.encode(mutant)
    d.need(module.count(body) == 1, "ambiguous mutation site")
    altered = module.replace(body, changed, 1)
    d.need(
        d.module(altered) == changed and d.expression(changed) == mutant, "mutant parse"
    )
    for bad in (
        module[:-1],
        module + b"\0",
        module.replace(d.EXPORT, d.EXPORT[:-1] + b"0", 1),
        module.replace(d.WRAPPER, d.WRAPPER[:-2] + b"\x08\x0b", 1),
    ):
        d.need(bad != module, "ineffective envelope control")
        try:
            d.module(bad)
        except ValueError:
            continue
        raise ValueError("malformed module was accepted")
    pairs = list(itertools.product(BOUNDARIES, repeat=2))
    (work / "observe.mjs").write_bytes(read(HERE / "observe.mjs", 65536))

    def observe(blob, inputs):
        (work / "inputs.json").write_text(
            json.dumps([[str(a), str(b)] for a, b in inputs])
        )
        (work / "app.wasm").write_bytes(blob)
        return strict_json(command(work, args.node, "observe.mjs"))

    observed = observe(module, [*pairs, point])
    mutated = observe(altered, [point])
    x, y = z3.BitVecs("node_x node_y", 64)

    def evaluate(term, a, b):
        val = z3.simplify(
            z3.substitute(term, (x, z3.BitVecVal(a, 64)), (y, z3.BitVecVal(b, 64)))
        )
        d.need(z3.is_bv_value(val), "concrete evaluation")
        n = val.as_long()
        return str(n if n < 1 << 63 else n - (1 << 64))

    graph_term = gr.expression(graph_tree, x, y)
    expected = [evaluate(graph_term, a, b) for a, b in [*pairs, point]]
    d.need(observed == expected, "Node boundary mismatch")
    d.need(
        mutated == [evaluate(d.symbolic(mutant, x, y), *point)]
        and mutated[0] != observed[-1],
        "ineffective Node mutation",
    )
    d.need(
        read(work / "source.spx", 262144) == src
        and read(work / "graph.json", 8 << 20) == graph_raw
        and read(package / "app.wasm", 1 << 20) == module
        and read(source, 262144) == src,
        "artifact drift",
    )
    row = {
        "source_sha256": sha(src),
        "graph_sha256": sha(graph_raw),
        "cli_graph_sha256": sha(cli_graph),
        "graph_revision": graph["revision"],
        "manifest_sha256": sha(manifest_raw),
        "module_sha256": sha(module),
        "body_sha256": sha(body),
        "body_hex": body.hex(),
        "graph_ast_sha256": sha(gr.lean(graph_tree).encode()),
        "mutation": {
            "kind": "invert_comparison",
            "module_sha256": sha(altered),
            "x_u64": str(point[0]),
            "y_u64": str(point[1]),
            "node_original": observed[-1],
            "node_mutant": mutated[0],
        },
        "node_boundary_pairs": len(pairs),
        "malformed_controls": 4,
    }
    return row, theorem(index, graph_tree, tree, body, mutant, point)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for k in ("compiler", "helper", "lean", "node", "scratch"):
        parser.add_argument("--" + k, type=Path, required=True)
    parser.add_argument("--source", type=Path, action="append")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    sources = args.source or [DARWIN / "fixture-graph-parametric.spx"] + [
        DARWIN / "fixtures" / (name + ".spx")
        for name in ("min", "max", "choose", "bucket")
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
            for p in ("replay.py", "decoder.py", "WasmExpr.lean", "observe.mjs")
        ]
        + [DARWIN / p for p in ("GraphExpr.lean", "graph_reify.py", "emit.rs")]
    )
    native = DARWIN / "graph-proof.json"
    if not args.source:
        files.append(native)
    before = [filehash(p) for p in files]
    source_hashes = [sha(read(p, 262144)) for p in sources]
    with tempfile.TemporaryDirectory(dir=args.scratch, prefix="wasm-select-") as tmp:
        work = Path(tmp)
        rows, checks = [], []
        for i, source in enumerate(sources):
            row, proof = case(args, work / str(i), source, i)
            rows.append(row)
            checks.append(proof)
        if not args.source:
            keys = ("source_sha256", "graph_sha256", "graph_ast_sha256")

            def identities(cases):
                return sorted(tuple(row[k] for k in keys) for row in cases)

            d.need(
                identities(rows)
                == identities(strict_json(read(native, 2 << 20))["cases"]),
                "linked arm64 graph mismatch",
            )
        lean_text = (
            "import Std\n"
            + read(DARWIN / "GraphExpr.lean", 262144).decode()
            + "\n"
            + read(HERE / "WasmExpr.lean", 262144).decode()
            + "\n"
            + "\n".join(checks)
        )
        (work / "Proof.lean").write_text(lean_text)
        version = command(work, args.lean, "--version").decode().strip()
        d.need(version.startswith("Lean (version 4.34.0,"), "unexpected Lean version")
        inventory = command(work, args.lean, "-j1", "Proof.lean").decode()
        inventory_check(inventory, len(rows))
    d.need(
        before == [filehash(p) for p in files]
        and source_hashes == [sha(read(p, 262144)) for p in sources]
        and source_hashes == [r["source_sha256"] for r in rows],
        "input drift",
    )
    result = {
        "schema": "semaprax.wasm-select.v1",
        "cases": rows,
        "lean": {
            "version": version,
            "axioms": inventory,
            "proof_sha256": sha(lean_text.encode()),
        },
        "z3": z3.get_full_version(),
        "tools": {
            f"{i}:{p.name}": h
            for i, (p, h) in enumerate(zip(files, before, strict=True))
        },
    }
    wire = (json.dumps(result, sort_keys=True, separators=(",", ":")) + "\n").encode()
    if args.verify:
        d.need(read(args.verify, 2 << 20) == wire, "receipt mismatch")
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
        z3.Z3Exception,
    ) as error:
        print(f"wasm-select refused: {error}", file=sys.stderr)
        sys.exit(2)
