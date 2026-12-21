"""Bind fresh linked arm64 words and whole Wasm bytes to the same selector source."""

import argparse
import json
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
WASM = HERE.parent / "wasm-select"
sys.path.insert(0, str(HERE))
import graph_proof_replay as native  # noqa: E402
from graph_proof_replay import gr, replay  # noqa: E402

need, read, sha = gr.need, replay.read, replay.digest
MODELS = [
    WASM / (name + ".lean")
    for name in (
        "Reachable",
        "WasmExpr",
        "Stack",
        "Module",
        "Status",
        "RoundTrip",
        "Translation",
        "Source",
    )
]
SOURCES = [HERE / "fixture-graph-parametric.spx"] + [
    HERE / "fixtures" / (name + ".spx") for name in ("min", "max", "choose", "bucket")
]


def joint(i, raw, module, words, other):
    # Only bounded integer arrays cross into the Lean syntax.
    return f"""
namespace Joint.Case{i}
set_option maxRecDepth 8192
set_option maxHeartbeats 1500000
def source : List Nat := {list(raw)}
def file : List Nat := {list(module)}
def words : List Nat := {words}
theorem agreement (x y : BitVec 64) (depth : BitVec 32) :
    let g := GraphProof.ast{i}
    let result := GraphExpr.evaluate g x y
    source = SelectorSource.render g 4 9 ∧
    Sequence.returned Sequence.archCond (Sequence.initial x y) words = some result ∧
    SelectorModule.run file x y depth = some ⟨[.i64 result], 0, x, y, 0⟩ ∧
    SelectorStatus.run file depth =
      some (SelectorStatus.expected (GraphExpr.evaluate g 4 9) depth) := by
  have wasm := SelectorSource.bound source file GraphProof.ast{i} 4 9 (by decide) x y depth
  exact ⟨wasm.2.1, GraphProof.case{i} x y, wasm.2.2.1, wasm.2.2.2.1⟩
#print axioms agreement
example : Sequence.decodeWords words.dropLast = none := by decide
example : SelectorSource.accepts source {list(other)} GraphProof.ast{i} 4 9 = false := by decide
example : SelectorSource.accepts (source ++ [10]) file GraphProof.ast{i} 4 9 = false := by decide
end Joint.Case{i}
"""


def inventory(text, count):
    head, sep, tail = text.partition("'Reachable.reset_call_returns'")
    native.inventory_check(head, count)
    rest = sep + tail
    for name in (
        "Reachable.reset_call_returns",
        "Reachable.decoded_reset_call_returns",
        "SelectorRoundTrip.parse_encode",
        "SelectorRoundTrip.returns",
    ):
        match = re.match(
            rf"'{re.escape(name)}' depends on axioms: \[(.*?)\]\s*", rest, re.S
        )
        need(
            match
            and all(
                a.strip() in {"propext", "Classical.choice", "Quot.sound"}
                for a in match.group(1).split(",")
            ),
            "unexpected Wasm proof inventory",
        )
        rest = rest[match.end() :]
    for i in range(count):
        match = re.match(
            rf"'Joint\.Case{i}\.agreement' depends on axioms: \[(.*?)\]\s*", rest, re.S
        )
        need(match, "missing joint proof")
        for ax in (a.strip() for a in match.group(1).split(",")):
            need(
                ax in {"propext", "Classical.choice", "Quot.sound"}
                or re.fullmatch(
                    rf"(?:(?:Sequence\.)?condition_equivalence|(?:GraphProof\.)?case{i})\._native\.bv_decide\.ax_\d+_\d+",
                    ax,
                ),
                "unexpected joint axiom: " + ax,
            )
        rest = rest[match.end() :]
    need(not rest.strip(), "unexpected Lean output")


def build(args, work, source, index, reference):
    row = replay.one(args, work, source)
    raw = read(work / "source.spx", 16384)
    graph_bytes = read(work / "graph.json", 8 << 20)
    graph = native.strict_json(graph_bytes)
    cli = replay.command(work, args.compiler, "graph", "source.spx")
    need(native.strict_json(cli) == graph, "CLI and native graphs differ")
    tree = gr.reify(graph)
    words = [int(w, 16) for w in row["words"]]
    theorem = native.generated(index, tree, words, gr.witness(tree))
    replay.command(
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
    module = read(work / "web/app.wasm", 1 << 20)
    row.update(module_sha256=sha(module), graph_ast_sha256=sha(gr.lean(tree).encode()))
    need(
        all(
            row[k] == reference[k]
            for k in (
                "source_sha256",
                "graph_sha256",
                "module_sha256",
                "graph_ast_sha256",
            )
        ),
        "module corpus mismatch",
    )
    need(
        read(work / "source.spx", 16384) == raw
        and sha(raw) == row["source_sha256"]
        and read(work / "graph.json", 8 << 20) == graph_bytes
        and sha(graph_bytes) == row["graph_sha256"]
        and sha(read(work / "probe", 64 << 20)) == row["image_sha256"],
        "artifact drift",
    )
    return row, theorem, (raw, module, words)


def run(args):
    need(
        platform.system() == "Darwin" and platform.machine() == "arm64",
        "requires Darwin arm64",
    )
    tools = [
        args.compiler,
        args.clang,
        args.helper,
        args.lean,
        Path(sys.executable),
        Path("/usr/bin/nm"),
    ]
    need(
        all(p.is_absolute() and p.is_file() for p in tools)
        and args.scratch.is_absolute()
        and args.scratch.is_dir()
        and (args.verify is None or args.verify.is_absolute()),
        "absolute paths required",
    )
    inputs = (
        tools
        + SOURCES
        + MODELS
        + [WASM / "module.json"]
        + [
            HERE / name
            for name in (
                "Sequence.lean",
                "Sequence.axioms",
                "GraphExpr.lean",
                "driver.c",
                "emit.rs",
                "joint_replay.py",
                "graph_proof_replay.py",
                "graph_reify.py",
                "sequence_replay.py",
                "replay.py",
                "macho.py",
                "validator.py",
            )
        ]
    )

    def pins():
        return {f"{i}:{p.name}": replay.pin(p) for i, p in enumerate(inputs)}

    before = pins()
    reference = native.strict_json(read(WASM / "module.json", 2 << 20))
    need(
        reference["schema"] == "semaprax.wasm-selector-module.v3"
        and reference["source_binding"] == "canonical-selector",
        "unexpected module profile",
    )
    with tempfile.TemporaryDirectory(dir=args.scratch, prefix="joint-") as tmp:
        work = Path(tmp)
        rows, proofs, artifacts = [], [], []
        for i, (source, case) in enumerate(
            zip(SOURCES, reference["cases"], strict=True)
        ):
            row, proof, artifact = build(args, work / str(i), source, i, case)
            rows.append(row)
            proofs.append(proof)
            artifacts.append(artifact)
        models = [read(p, 262144).decode() for p in MODELS]
        need(models[0].startswith("import Std\n"), "unexpected imports")
        models[0] = models[0].removeprefix("import Std\n")
        combined = "\n".join(
            [
                read(HERE / "Sequence.lean", 262144).decode(),
                read(HERE / "GraphExpr.lean", 262144).decode(),
                *proofs,
                *models,
                *(
                    joint(i, *item, artifacts[(i + 1) % len(rows)][1])
                    for i, item in enumerate(artifacts)
                ),
            ]
        )
        (work / "Joint.lean").write_text(combined)
        version = replay.command(work, args.lean, "--version").decode().strip()
        need(version.startswith("Lean (version 4.34.0,"), "unexpected Lean")
        proc = subprocess.run(
            [args.lean, "-j1", "Joint.lean"],
            cwd=work,
            timeout=240,
            capture_output=True,
            env=dict(PATH="/usr/bin:/bin", LC_ALL="C", HOME=tmp, TMPDIR=tmp),
        )
        if proc.returncode or proc.stderr:
            detail = proc.stderr or proc.stdout
            pos = max(0, detail.find(b"error:") - 50)
            raise ValueError(f"joint proof refused: {detail[pos : pos + 950]!r}")
        need(len(proc.stdout) <= 2 << 20, "proof output bound")
        axioms = proc.stdout.decode()
        inventory(axioms, len(rows))
    need(pins() == before, "input drift")
    return dict(
        schema="semaprax.joint-selector.v1",
        tools=before,
        cases=rows,
        lean=dict(version=version, proof_sha256=sha(combined.encode()), axioms=axioms),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "helper", "lean", "clang", "scratch"):
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        wire = (
            json.dumps(run(args), sort_keys=True, separators=(",", ":")) + "\n"
        ).encode()
        if args.verify:
            need(wire == read(args.verify, 2 << 20), "joint receipt mismatch")
        sys.stdout.buffer.write(wire)
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print("joint replay refused:", error, file=sys.stderr)
        sys.exit(2)
