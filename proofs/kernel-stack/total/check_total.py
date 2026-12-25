"""Prove the resource conditions and replay the scalar file theorem on the pinned corpus."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "codec"))
import codec_replay as codec  # noqa: E402

r = codec.r
need = r.need
CODEC = "e19038cf04368c7625b0afd6a737d0b21c8d87a336aa26faa33fbde113d96a37"
PARTS = [
    HERE / (name + ".lean")
    for name in (
        "Typing Static Length Slots Payload Acceptance All Bounds Capacity Allowed "
        "StreamTotal HeaderTotal Success Complete Certificate Controls"
    ).split()
]
GENERAL = [
    "CoreBytes.StackProof." + name
    for name in (
        "Typed.prefixCheck Typed.check weight_le bodyLength Above.append aboveLower aboveArgs "
        "initialAccess payloadTyped unframe ordinary resetReady staticAcceptance Capacity.body "
        "supportedImage allAllowed streamTotal bodyTotal headerTotal completeImage "
        "sufficient_iff emits completeProgram estimate_sound fits_sound "
        "protectedSlots checkWrites smallBudget"
    ).split()
]


def reference():
    raw = r.read(codec.HERE / "receipt.json")
    need(r.sha(raw) == CODEC, "codec receipt drift")
    return json.loads(raw, object_pairs_hook=r.unique)


def pins(args, prior):
    base = codec.pins(args, prior)
    need(base == reference()["pins"], "codec inputs changed")
    new = {
        path.name: r.sha(r.read(path)) for path in [*PARTS, Path(__file__).resolve()]
    }
    need(len(new) == len(PARTS) + 1 and not new.keys() & base.keys(), "ambiguous pin")
    return base | new | {"codec": CODEC}


def plain_build(compiler, work):
    """Build the same private source again without `--certify`."""
    r.run(work, compiler, "build", "case.spx", *r.TARGET[:2], "-o", "plain")
    return r.read(work / "plain/app.wasm")


def plain_case(program, main, raw, ranks):
    automatic = f"""
theorem plainExecutes :
    ∃ bytes r o, Codec.compileFile 256 program {main} true = some bytes ∧
      decode bytes = some (Bridge.Build.image program {main} true) ∧
      Eval program [] (.call {main} []) r ∧ Reaches program (.call {main} []) r ∧
      Bridge.MatchesResult r o ∧ ∃ k, ∀ n ≥ k, ∀ d, runFile bytes n d = some o :=
  completeProgram admitted plainRoom ranked
#print axioms plainExecutes
"""
    return f"""
theorem plainRoom : sufficient 256 (Bridge.Build.image program {main} true) = true :=
  fits_sound (by decide)
theorem plainWritten : Codec.compileFile 256 program {main} true = some {r.array(raw)} := by
  decide
theorem plainMatches :
    projected (Bridge.Build.image program {main} true) = {r.array(raw)} :=
  Option.some.inj ((emits admitted plainRoom).symm.trans plainWritten)
#print axioms plainRoom
#print axioms plainWritten
#print axioms plainMatches
{automatic if ranks else ""}"""


def case(i, program, main, raw, plain):
    ranks = r.ranks.witness(program, main)
    automatic = ""
    if ranks:
        automatic = f"""
{ranks}
theorem executes :
    ∃ bytes r o, Codec.compileFile 256 program {main} = some bytes ∧
      decode bytes = some (Bridge.Build.image program {main}) ∧
      Eval program [] (.call {main} []) r ∧ Reaches program (.call {main} []) r ∧
      Bridge.MatchesResult r o ∧ ∃ k, ∀ n ≥ k, ∀ d, runFile bytes n d = some o :=
  completeProgram admitted room ranked
#print axioms executes
"""
    return f"""
namespace ResourceCase{i}
open Kernel0 KernelStack CoreBytes CoreBytes.StackProof
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
def program : Program := {r.array(map(r.function, program))}
theorem admitted : Bridge.admit program {main} = true := by decide
theorem room : sufficient 256 (Bridge.Build.image program {main}) = true :=
  fits_sound (by decide)
theorem matchesProduction : projected (Bridge.Build.image program {main}) = {r.array(raw)} := by
  have actual : Codec.compileFile 256 program {main} = some {r.array(raw)} := by decide
  exact Option.some.inj ((emits admitted room).symm.trans actual)
#print axioms room
#print axioms matchesProduction
{automatic}
{plain_case(program, main, plain, ranks)}
end ResourceCase{i}
""".encode()


def audit(output, shared):
    expected = GENERAL.copy()
    for i, name in enumerate(r.CASES):
        expected.extend([f"ResourceCase{i}.room", f"ResourceCase{i}.matchesProduction"])
        if name != "countdown":
            expected.append(f"ResourceCase{i}.executes")
        expected.extend(
            f"ResourceCase{i}.{key}"
            for key in ("plainRoom", "plainWritten", "plainMatches")
        )
        if name != "countdown":
            expected.append(f"ResourceCase{i}.plainExecutes")
    found = codec.declarations(output)
    need({k: v for k, v in found.items() if k in shared} == shared, "codec axiom drift")
    need([k for k in found if k not in shared] == expected, "resource axiom inventory")
    return found


def replay(args):
    need(
        all(t.is_absolute() and t.is_file() for t in (args.compiler, args.lean))
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute tools and scratch required",
    )
    old = r.read(args.verify) if args.verify else None
    prior, checked = codec.reference(), reference()
    ids = pins(args, prior)
    shared = {
        k: v
        for k, v in checked["lean"]["axioms"].items()
        if not k.startswith("StackCase")
    }
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        version = r.run(work, args.lean, "--version").decode().strip()
        need(version == checked["lean"]["version"], "Lean version mismatch")
        chunks = [r.read(path) for path in [*r.PARTS, *codec.PARTS, *PARTS]]
        cases = {}
        for i, name in enumerate(r.CASES):
            source = r.read(codec.STACK / "cases" / f"{name}.spx", 65536)
            graph, raw, js = codec.build(args.compiler, work / name, source)
            program, main, item = codec.bind(prior["cases"][i], source, graph, raw, js)
            expected = {
                k: v for k, v in checked["cases"][name].items() if k != "controls"
            }
            need(item == expected, "codec case mismatch")
            plain = plain_build(args.compiler, work / name)
            need(
                r.sha(plain) == prior["cases"][i]["plain"]["module"],
                "plain module mismatch",
            )
            chunks.append(case(i, program, main, raw, plain))
            cases[name] = dict(
                **item,
                size=len(raw),
                plain=dict(module=r.sha(plain), size=len(plain)),
                fuel=256,
            )
        content = b"\n".join(chunks)
        proof = work / "Resources.lean"
        proof.write_bytes(content)
        output = r.run(work, args.lean, "-j1", proof.name, timeout=420)
        need(r.read(proof, 8 * r.LIMIT) == content, "proof drift")
        axioms = audit(output, shared)
        need(pins(args, prior) == ids, "input drift")

    evidence = dict(
        schema="semaprax.kernel-stack.total.v1",
        pins=ids,
        cases=cases,
        lean=dict(version=version, proof=r.sha(content), axioms=axioms),
    )
    return serialize(evidence, old, args.verify)


def serialize(evidence, old, path):
    raw = (json.dumps(evidence, sort_keys=True, separators=(",", ":")) + "\n").encode()
    need(old is None or raw == old == r.read(path), "stale receipt")
    return raw


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "lean", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    try:
        sys.stdout.buffer.write(replay(parser.parse_args()))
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
