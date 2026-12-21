"""Verify a fresh scalar program and release a receipt or the exact verified bytes."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import codec_replay as codec  # noqa: E402

sys.path.insert(0, str(HERE.parent / "total"))
import check_total as total  # noqa: E402

r, need = codec.r, codec.need
FINITE_PARTS = [
    *total.PARTS,
    total.HERE / "Recursive.lean",
    total.HERE / "DepthControl.lean",
]
FINITE_NAMES = total.GENERAL + [
    "CoreBytes.StackProof." + n
    for n in (
        "recursiveProgram",
        "recursiveMatches",
        "depthBoundary",
        "depthCallControl",
    )
]


def additional(main):
    return f"""
namespace StackCase0
open Kernel0 KernelStack
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
theorem written : CoreBytes.Codec.compileFile 256 program {main} = some file := by decide
theorem constructed :
    ∃ r o, Eval program [] (.call {main} []) r ∧ Reaches program (.call {main} []) r ∧
      Bridge.MatchesResult r o ∧ ∃ k, ∀ n ≥ k, ∀ d, CoreBytes.runFile file n d = some o :=
  CoreBytes.Codec.compiled written ranked
#print axioms written
#print axioms constructed
end StackCase0
""".encode()


def finite_case(main):
    return f"""
namespace StackCase0
open Kernel0 KernelStack CoreBytes CoreBytes.StackProof Bridge.Build
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
theorem room : sufficient 256 (image program {main}) = true := fits_sound (by decide)
theorem written : Codec.compileFile 256 program {main} = some file := by decide
theorem bytesExact : projected (image program {main}) = file :=
  Option.some.inj ((emits admitted room).symm.trans written)
theorem constructed :
    ∃ r, observed r = result ∧ Eval program [] (.call {main} []) r ∧
      Reaches program (.call {main} []) r ∧ Bridge.MatchesResult r report ∧
      ∃ k, ∀ n ≥ k, ∀ d, runFile file n d = some report := by
  have seen : runFile (projected (image program {main})) {r.FUEL} 0 = some report := by
    rw [bytesExact]
    exact executed
  have within : ¬ Bridge.Limit report := by
    intro hit
    exact (by decide : report.depth ≠ 257) hit.2.1
  obtain ⟨bytes, r, built, _, answer⟩ :=
    recursiveMatches admitted room evaluated seen within
  have eq := Option.some.inj (built.symm.trans written)
  subst bytes
  exact ⟨r, answer⟩
#print axioms room
#print axioms written
#print axioms bytesExact
#print axioms constructed
end StackCase0
""".encode()


def audit(output, *, finite=False, ranked=True):
    # The original replay and its whole-module extension run over the same
    # program and literal file. Check both inventories, including their order.
    left, first, right = output.partition(b"'CoreBytes.Codec.readU32'")
    need(first, "missing writer inventory")
    baseline = r.audit(left, 1, {0} if ranked else set())
    extra = codec.declarations(first + right)
    expected = codec.GENERAL.copy()
    if finite:
        expected.extend(FINITE_NAMES)
        expected.extend(
            ["StackCase0.room", "StackCase0.written", "StackCase0.bytesExact"]
        )
    else:
        expected.append("StackCase0.written")
    expected.append("StackCase0.constructed")
    need(
        list(extra) == expected and not baseline.keys() & extra.keys(),
        "writer inventory",
    )
    return baseline | extra


def pins(args):
    tools = [args.compiler, args.lean, args.node, Path(sys.executable)]
    paths = [
        *tools,
        *r.PARTS,
        *codec.PARTS,
        codec.STACK / "replay.py",
        codec.STACK / "artifacts.py",
        codec.STACK / "reify.py",
        codec.STACK / "core/trace.py",
        r.trace.SCRIPT,
        codec.STACK / "core/witness.py",
        codec.STACK / "core/ranks.py",
        r.artifacts.RUNTIME,
        HERE / "codec_replay.py",
        HERE / "verify.py",
        total.HERE / "check_total.py",
    ]
    if args.finite:
        paths.extend(FINITE_PARTS)
    hashes = {}
    for i, path in enumerate(paths):
        need(path.is_absolute() and path.is_file(), "absolute tools required")
        with path.open("rb") as stream:
            hashes[f"{i}:{path.name}"] = hashlib.file_digest(
                stream, "sha256"
            ).hexdigest()
    return hashes


def verify(args):
    need(
        args.scratch.is_absolute() and args.scratch.is_dir(),
        "absolute scratch directory required",
    )
    old = r.read(args.verify) if args.verify else None
    source = r.read(args.source, 65536)
    supplied = r.read(args.artifact) if args.artifact else None
    inputs = pins(args)
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        version = r.run(work, args.lean, "--version").decode().strip()
        need(version.startswith("Lean (version 4.34.0,"), "unexpected Lean")
        chunk, row = r.build(args, work, 0, source)
        if args.finite:
            need(row["depth"] < 257, "depth limit reached")
        else:
            need(row["ranked"], "a checked decreasing call rank below 256 is required")
        module = work / "0/web/app.wasm"
        raw = r.read(module)
        need(row["module"] == r.sha(raw), "built module drift")
        need(supplied is None or supplied == raw, "artifact mismatch")
        chunks = [
            *map(r.read, r.PARTS),
            chunk,
            *map(r.read, codec.PARTS),
            *map(r.read, FINITE_PARTS if args.finite else []),
            finite_case(row["entry"]) if args.finite else additional(row["entry"]),
        ]
        content = b"\n".join(chunks)
        proof = work / "CheckedFile.lean"
        proof.write_bytes(content)
        axioms = audit(
            r.run(work, args.lean, "-j1", proof.name, timeout=420),
            finite=args.finite,
            ranked=row["ranked"],
        )
        need(
            r.read(proof, 8 * r.LIMIT) == content and r.read(module) == raw,
            "proof or module drift",
        )
        need(
            r.read(args.source, 65536) == source and inputs == pins(args), "input drift"
        )
        need(supplied is None or r.read(args.artifact) == supplied, "artifact drift")
    evidence = dict(
        schema=(
            "semaprax.kernel-stack.finite-file.v1"
            if args.finite
            else "semaprax.kernel-stack.checked-file.v1"
        ),
        pins=inputs,
        case=row,
        lean=dict(version=version, proof=r.sha(content), axioms=axioms),
    )
    receipt = (
        json.dumps(evidence, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()
    need(old is None or old == receipt == r.read(args.verify), "stale receipt")
    return raw if args.emit_wasm else receipt


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("source", "compiler", "node", "lean", "scratch", "artifact", "verify"):
        parser.add_argument(
            "--" + name, type=Path, required=name not in ("artifact", "verify")
        )
    parser.add_argument(
        "--finite",
        action="store_true",
        help="prove a completed evaluation and non-limit run, allowing cyclic call graphs",
    )
    parser.add_argument(
        "--emit-wasm", action="store_true", help="write verified bytes instead of JSON"
    )
    try:
        sys.stdout.buffer.write(verify(parser.parse_args()))
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        RecursionError,
        subprocess.TimeoutExpired,
    ) as exc:
        sys.exit(f"refused: {exc}")
