"""Replay the v4 scalar corpus against the independent scalar Wasm writer."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
STACK = HERE.parent
sys.path.insert(0, str(STACK))
import replay as r  # noqa: E402

V4 = "b517f389e6e479d561ca706156c7a95cf6a63782831707535ab7bdc3ddbd8bc1"
PARTS = [
    HERE / (name + ".lean")
    for name in (
        "Immediate Framing Opcode Stream Section Closed "
        "Headers Functions Envelope Serialize Whole"
    ).split()
]
GENERAL = [
    "CoreBytes.Codec." + name
    for name in (
        "readU32 read32 read64 unsignedBounds signedBounds edgeEncodings rejectedImmediates "
        "readCountItems readItems readFramedSection readAtom roundTrip framed vectorRead sectionRead "
        "typeRead importRead indexRead exportRead typedRead envelopeRead encodeRead compileRead compiled"
    ).split()
]
CONTROLS = ["skipped", "localCount", "notAdmitted"]
need = r.need


def reference():
    raw = r.read(STACK / "receipt.json")
    need(r.sha(raw) == V4, "v4 receipt drift")
    data = json.loads(raw, object_pairs_hook=r.unique)
    need(
        data["schema"] == "semaprax.kernel-stack.v5"
        and len(data["cases"]) == len(r.CASES) == 21,
        "v4 inventory",
    )
    return data


def pins(args, prior):
    # The v4 indices identify the inputs, independent of executable aliases.
    original = {"0:semaprax": args.compiler, "1:lean": args.lean}
    original.update(
        {
            f"{i}:{path.name}": path
            for i, path in enumerate(
                [
                    *r.PARTS,
                    STACK / "replay.py",
                    STACK / "artifacts.py",
                    STACK / "reify.py",
                    STACK / "core/trace.py",
                    r.trace.SCRIPT,
                    STACK / "core/witness.py",
                    STACK / "core/ranks.py",
                    r.artifacts.RUNTIME,
                    *(STACK / "cases" / f"{name}.spx" for name in r.CASES),
                ],
                4,
            )
        }
    )
    inputs = original | {
        "python": Path(sys.executable),
        "codec_replay.py": Path(__file__).resolve(),
        "v4": STACK / "receipt.json",
        **{path.name: path for path in PARTS},
    }
    hashes = {}
    for key, path in inputs.items():
        with path.open("rb") as stream:
            hashes[key] = hashlib.file_digest(stream, "sha256").hexdigest()
    need(hashes["v4"] == V4, "v4 receipt drift")
    for key in original:
        need(hashes[key] == prior["pins"][key], f"v4 input drift: {key}")
    return hashes


def build(compiler, work, source):
    work.mkdir()
    path = work / "case.spx"
    path.write_bytes(source)
    r.run(work, compiler, "fmt", path.name, "--check")
    graph = r.run(work, compiler, "graph", path.name)
    r.run(work, compiler, "build", path.name, *r.TARGET, "-o", "web")
    need(r.read(path) == source, "compiler input drift")
    return graph, r.read(work / "web/app.wasm"), r.read(work / "web/semaprax.js")


def bind(row, source, graph, raw, runtime):
    hashes = dict(
        source=r.sha(source),
        graph=r.sha(graph),
        module=r.sha(raw),
        runtime=r.sha(runtime),
    )
    for key, value in hashes.items():
        need(row[key] == value, f"v4 {key} mismatch")
    parsed = json.loads(graph, object_pairs_hook=r.unique)
    program = r.reify(parsed)
    functions, main = r.artifacts.parse(raw)
    ids = [f["id"] for f in program]
    need(
        ids == row["functions"]
        and main == row["entry"]
        and ids[main] == parsed["entrypoint"],
        "v4 entry or table mismatch",
    )
    for fn, body in zip(program, functions, strict=True):
        need(
            fn["params"] == body["params"] and fn["ret"] == body["ret"],
            "function signature mismatch",
        )
    ranked = bool(r.ranks.witness(program, main))
    need(ranked is row["ranked"], "v4 rank mismatch")
    return program, main, dict(**hashes, functions=ids, entry=main, ranked=ranked)


def mutations(compiler, root, source, raw, row):
    # The two short-circuited calls leave app.danger's literal unobserved.
    old = b"7 / n > 3"
    need(
        source.count(old) == 1
        and row["functions"] == ["app.danger", "app.main"]
        and row["edit"] == [209, 7, 6],
        "unexpected lazy case",
    )
    revised = source.replace(old, b"6 / n > 3")
    graph, changed, _ = build(compiler, root / "skipped", revised)
    i, before, after = row["edit"]
    need(
        raw[i] == before and changed == raw[:i] + bytes([after]) + raw[i + 1 :],
        "skipped edit differs from compiler",
    )
    r.artifacts.parse(changed)
    # First body has one group containing one boolean result slot.
    prologue = raw.index(r.artifacts.PROLOGUE)
    j = prologue - 2
    need(raw[j - 1 : j + 2] == bytes([1, 1, r.artifacts.BOOL]), "unexpected locals")
    malformed = raw[:j] + b"\x02" + raw[j + 1 :]
    try:
        r.artifacts.parse(malformed)
    except ValueError as exc:
        need(str(exc) == "local group", "wrong local rejection")
    else:
        raise ValueError("altered local count accepted")
    return dict(
        skipped=dict(
            source=r.sha(revised),
            graph=r.sha(graph),
            module=r.sha(changed),
            edit=row["edit"],
        ),
        localCount=dict(module=r.sha(malformed), edit=[j, 1, 2]),
    )


def negative(edits, main):
    i, _, after = edits["skipped"]["edit"]
    j, _, count = edits["localCount"]["edit"]
    return f"""
theorem skipped :
    CoreBytes.runFile file 256 0 = some ⟨.returned 64, 0, []⟩ ∧
    CoreBytes.runFile (file.set {i} {after}) 256 0 = some ⟨.returned 64, 0, []⟩ ∧
    (CoreBytes.Codec.sectionOf (file.set {i} {after})).isSome = true ∧
    CoreBytes.Codec.sectionOf (file.set {i} {after}) ≠ CoreBytes.Codec.sectionOf file ∧
    CoreBytes.Codec.compileFile 256 program {main} ≠ some (file.set {i} {after}) := by
  rw [exactFile]
  decide
theorem localCount :
    (CoreBytes.decode (file.set {j} {count})).isNone = true ∧
    CoreBytes.Codec.sectionOf (file.set {j} {count}) ≠ CoreBytes.Codec.sectionOf file ∧
    CoreBytes.Codec.compileFile 256 program {main} ≠ some (file.set {j} {count}) := by
  rw [exactFile]
  decide
theorem notAdmitted :
    Bridge.admit [⟨[], .int, .boolLit true, [], []⟩] 0 = false ∧
    (Bridge.Build.buildImage [⟨[], .int, .boolLit true, [], []⟩] 0).isNone = true ∧
    CoreBytes.Codec.compileFile 256 [⟨[], .int, .boolLit true, [], []⟩] 0 = none := by decide
#print axioms skipped
#print axioms localCount
#print axioms notAdmitted
"""


def execution(program, main):
    ranked = r.ranks.witness(program, main)
    if not ranked:
        return ""
    return (
        ranked
        + f"""
theorem automatic :
    ∃ r o, Eval program [] (.call {main} []) r ∧ Reaches program (.call {main} []) r ∧
      Bridge.MatchesResult r o ∧ ∃ k, ∀ n ≥ k, ∀ d, CoreBytes.runFile file n d = some o :=
  CoreBytes.Codec.compiled exactFile ranked
#print axioms automatic
"""
    )


def case(i, program, main, raw, controls=None):
    return f"""
namespace StackCase{i}
open Kernel0 KernelStack
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
def program : Prog := {r.array(map(r.function, program))}
def file : Bytes := {r.array(raw)}
theorem codec :
    Bridge.admit program {main} = true ∧
    (CoreBytes.Codec.sectionOf file).isSome = true ∧
    (CoreBytes.Codec.codeSection 256 (Bridge.Build.image program {main})).isSome = true ∧
    CoreBytes.Codec.sectionOf file = CoreBytes.Codec.codeSection 256
      (Bridge.Build.image program {main}) := by decide
theorem exactFile : CoreBytes.Codec.compileFile 256 program {main} = some file := by decide
#print axioms codec
#print axioms exactFile
{execution(program, main)}
{negative(controls, main) if controls else ""}
end StackCase{i}
""".encode()


def audit(output, shared):
    expected = GENERAL.copy()
    for i, name in enumerate(r.CASES):
        expected.append(f"StackCase{i}.codec")
        expected.append(f"StackCase{i}.exactFile")
        if name != "countdown":
            expected.append(f"StackCase{i}.automatic")
        if name == "lazy":
            expected.extend(f"StackCase{i}.{key}" for key in CONTROLS)
    found = declarations(output)
    need({k: v for k, v in found.items() if k in shared} == shared, "v4 axiom drift")
    need([k for k in found if k not in shared] == expected, "codec axiom inventory")
    return found


def declarations(output):
    found = {}
    for line in output.decode().splitlines():
        match = re.fullmatch(
            r"'([.\w]+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]+)\])",
            line,
        )
        need(match and match[1] not in found, "unexpected Lean output: " + line[:120])
        axioms = match[2].split(", ") if match[2] else []
        need(
            set(axioms) <= {"propext", "Classical.choice", "Quot.sound"},
            "unapproved axiom",
        )
        found[match[1]] = axioms
    return found


def replay(args):
    need(
        all(t.is_absolute() and t.is_file() for t in (args.compiler, args.lean))
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute tools and scratch required",
    )
    old = r.read(args.verify) if args.verify else None
    prior = reference()
    ids = pins(args, prior)
    shared = {
        k: v
        for k, v in prior["lean"]["axioms"].items()
        if not k.startswith("StackCase")
    }
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        version = r.run(work, args.lean, "--version").decode().strip()
        need(version == prior["lean"]["version"], "Lean version mismatch")
        chunks = [r.read(path) for path in [*r.PARTS, *PARTS]]
        cases = {}
        for i, name in enumerate(r.CASES):
            source = r.read(STACK / "cases" / f"{name}.spx", 65536)
            graph, raw, js = build(args.compiler, work / name, source)
            row = prior["cases"][i]
            program, main, item = bind(row, source, graph, raw, js)
            if name == "lazy":
                item["controls"] = mutations(args.compiler, work, source, raw, row)
            chunks.append(case(i, program, main, raw, item.get("controls")))
            cases[name] = item
        need(
            {name for name, case_data in cases.items() if not case_data["ranked"]}
            == {"countdown"},
            "unexpected rank coverage",
        )
        content = b"\n".join(chunks)
        proof = work / "Codec.lean"
        proof.write_bytes(content)
        output = r.run(work, args.lean, "-j1", proof.name, timeout=420)
        need(r.read(proof, 8 * r.LIMIT) == content, "proof drift")
        axioms = audit(output, shared)
        need(pins(args, prior) == ids, "input drift")

    evidence = dict(
        schema="semaprax.kernel-stack.codec.v1",
        pins=ids,
        cases=cases,
        lean=dict(version=version, proof=r.sha(content), axioms=axioms),
    )
    raw = (json.dumps(evidence, sort_keys=True, separators=(",", ":")) + "\n").encode()
    need(old is None or raw == old == r.read(args.verify), "stale receipt")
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
