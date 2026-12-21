"""Prove selector results from complete freshly emitted Wasm files."""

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
import stack_replay as stack  # noqa: E402
import private_entry  # noqa: E402
from stack_replay import DARWIN, arr, d, reach, replay  # noqa: E402


def controls(raw):
    # Generate edits from decoded positions solely for negative tests. The
    # positive Lean theorem receives the entire file without a position map.
    reader = d.Reader(raw)
    reader.take(8)
    offsets = {}
    for tag in (1, 2, 3, 6, 7, 10):
        d.need(reader.byte() == tag, "unexpected section")
        n = reader.uleb()
        offsets[tag] = reader.pos, n
        reader.take(n)
    reader.done()
    types, imports, functions, globals_, exports, code = (
        offsets[tag][0] for tag in (1, 2, 3, 6, 7, 10)
    )
    bodies = d.Reader(raw[code:])
    d.need(bodies.uleb() == 3, "unexpected code count")
    bodies.take(bodies.uleb())
    main_size = code + bodies.pos
    size = bodies.uleb()
    main = code + bodies.pos
    bodies.take(size)
    wrapper_size = code + bodies.pos
    # Every substitution changes one byte without changing the enclosing
    # length. Each invalid section must independently fail Lean extraction.
    points = {
        "version": 4,
        "section_order": 8,
        "signature": types + 3,
        "import_namespace": imports + 2,
        "import_signature": functions - 3,
        "helper_signature": functions + 1,
        "depth_mutability": globals_ + 2,
        "export_name": exports + 2,
        "export_index": exports + offsets[7][1] - 1,
        "code_size": code - 1,
        "code_count": code,
        "helper_size": code + 1,
        "main_size": main_size,
        "main_local_type": main + 2,
        "main_guard": main + 15,
        "main_guard_limit": main + 13,
        "main_guard_status": main + 19,
        "main_literal_type": main + 24,
        "main_call_target": main + 29,
        "main_store_local": main + 31,
        "main_decrement": main + 36,
        "main_result_local": main + 40,
        "main_end": main + 41,
        "wrapper_size": wrapper_size,
    }
    edits = {
        name: (
            f"file.set {i} {raw[i] ^ 1}",
            raw[:i] + bytes([raw[i] ^ 1]) + raw[i + 1 :],
        )
        for name, i in points.items()
    }
    # The type section length fits in one byte. Encode the same value using
    # a redundant high zero group without changing the payload.
    d.need(types == 10 and raw[9] < 128, "type length")
    over = bytes([raw[9] | 128, 0])
    edits["overlong_size"] = (
        f"file.take 9 ++ {arr(over)} ++ file.drop 10",
        raw[:9] + over + raw[10:],
    )
    edits["truncated"] = ("file.dropLast", raw[:-1])
    edits["trailing_section"] = ("file ++ [0, 0]", raw + b"\x00\x00")
    return edits


def source_proof(i, source, a, b):
    if source is None:
        return ""
    # Interpolate literal bytes only. No source token is Lean syntax.
    return f"""
def source : SelectorModule.Bytes := {arr(source)}
theorem sourceResult (x y : BitVec 64) (depth : BitVec 32) :
    let g := FreshReachable.graph{i}
    let outcome := SelectorStatus.expected (GraphExpr.evaluate g {a} {b}) depth
    SelectorSource.simple g = true ∧ source = SelectorSource.render g {a} {b} ∧
    SelectorModule.run file x y depth = some ⟨[.i64 (GraphExpr.evaluate g x y)], 0, x, y, 0⟩ ∧
    SelectorStatus.run file depth = some outcome ∧
    SelectorModule.runMain file depth = SelectorStatus.erase outcome := by
  exact SelectorSource.bound source file FreshReachable.graph{i} {a} {b}
    (by decide) x y depth
#print axioms sourceResult
example : SelectorSource.accepts (source ++ [10]) file FreshReachable.graph{i} {a} {b} = false ∧
          SelectorSource.accepts source file FreshReachable.graph{i} {a ^ 8} {b} = false ∧
          source ≠ SelectorSource.render (.choose .eq .x .x FreshReachable.graph{i} .x) {a} {b} := by decide
"""


def module_proof(i, raw, altered, changed_call, row, edits, source):
    helper, wrapper = reach.bodies(raw)
    helper_status = raw.index(helper) + 19
    d.need(raw.count(helper) == 1 and raw[helper_status] == 18, "helper guard location")
    refusals = "\n".join(
        f"-- {label}\nexample : SelectorModule.extract ({edit}) = none := by decide"
        for label, (edit, _) in edits.items()
    )
    witness = row["mutation"]
    x, y = witness["x_u64"], witness["y_u64"]
    changed = int(witness["node_mutant"]) % (1 << 64)
    original = int(witness["node_original"]) % (1 << 64)
    entry = row["private_entry"]
    a, b = entry["arguments"]
    c, e = entry["mutated_arguments"]
    answer, mutant = (int(entry["results"][key]) for key in ("entry", "mutant"))
    return f"""
namespace FreshModule.Case{i}
-- Normalization traverses complete bounded module literals as lists.
set_option maxRecDepth 8192
set_option maxHeartbeats 1500000
def file : SelectorModule.Bytes := {arr(raw)}
def altered : SelectorModule.Bytes := {arr(altered)}
def changedCall : SelectorModule.Bytes := {arr(changed_call)}
{refusals}
theorem returns (x y : BitVec 64) (depth : BitVec 32) :
    SelectorModule.run file x y depth =
      some ⟨[.i64 (GraphExpr.evaluate FreshReachable.graph{i} x y)], 0, x, y, 0⟩ := by
  have parsed : SelectorModule.extract file = some ({arr(wrapper)}, {arr(helper)}, {a}, {b}) := by decide
  unfold SelectorModule.run
  rw [parsed]
  exact FreshStack.case{i} x y depth
#print axioms returns
theorem privateEntry :
    SelectorModule.runMain file 0 =
      some (GraphExpr.evaluate FreshReachable.graph{i} {a} {b}, 0) := by decide
#print axioms privateEntry
theorem privateStatus (d : BitVec 32) :
    let answer := GraphExpr.evaluate FreshReachable.graph{i} {a} {b}
    let outcome := if d.toNat < 255 ∨ d.toNat = 4294967295 then
        SelectorStatus.Outcome.returned answer d
      else if d.toNat = 255 then SelectorStatus.Outcome.failed .helper 6 18 257
      else SelectorStatus.Outcome.failed .caller 6 18 (d + 1)
    SelectorStatus.run file d = some outcome ∧
      SelectorModule.runMain file d = SelectorStatus.erase outcome := by
  have parsed : SelectorModule.extract file = some ({arr(wrapper)}, {arr(helper)}, {a}, {b}) := by decide
  have decoded : SelectorStack.decode {arr(wrapper)} {arr(helper)} =
      some ⟨Reachable.reset, Reachable.entry, SelectorStack.lower FreshReachable.wasm{i} .done,
            Reachable.exit⟩ := by decide
  have same : WasmSelect.evaluate FreshReachable.wasm{i} (BitVec.ofNat 64 {a}) (BitVec.ofNat 64 {b}) =
      GraphExpr.evaluate FreshReachable.graph{i} {a} {b} := by decide
  have result := SelectorStatus.classified _ _ _ _ _ _ d parsed decoded
  dsimp only at result
  rw [same, SelectorStatus.partition] at result
  exact result
#print axioms privateStatus
-- This route starts at the independent graph, with no supplied body slice.
-- Replacing even an unobserved constant must break the byte binding.
theorem translation (x y : BitVec 64) (depth : BitVec 32) :
    let outcome := SelectorStatus.expected
      (GraphExpr.evaluate FreshReachable.graph{i} {a} {b}) depth
    SelectorModule.run file x y depth =
      some ⟨[.i64 (GraphExpr.evaluate FreshReachable.graph{i} x y)], 0, x, y, 0⟩ ∧
    SelectorStatus.run file depth = some outcome ∧
    SelectorModule.runMain file depth = SelectorStatus.erase outcome := by
  exact SelectorTranslation.validated file FreshReachable.graph{i} {a} {b}
    (by decide) x y depth
#print axioms translation
{source_proof(i, source, a, b)}
example : SelectorTranslation.accepts altered FreshReachable.graph{i} {a} {b} = false ∧
          SelectorTranslation.accepts changedCall FreshReachable.graph{i} {a} {b} = false ∧
          SelectorTranslation.accepts (file.set {helper_status} 19) FreshReachable.graph{i} {a} {b} = false := by decide
example : SelectorModule.runMain file 0 = some ({answer}, 0) ∧
          SelectorModule.runMain file 254 = some ({answer}, 254) ∧
          SelectorModule.runMain file 255 = none ∧
          SelectorModule.runMain file 256 = none := by decide
example : SelectorModule.extract changedCall = some ({arr(wrapper)}, {arr(helper)}, {c}, {e}) ∧
          ({a} : Nat) ≠ {c} ∧
          SelectorModule.runMain changedCall 0 = some ({mutant}, 0) ∧
          GraphExpr.evaluate FreshReachable.graph{i} {c} {e} = {mutant} := by decide
example : SelectorModule.result file {x} {y} = some {original} ∧
          SelectorModule.result altered {x} {y} = some {changed} ∧
          ({original} : BitVec 64) ≠ {changed} := by decide
end FreshModule.Case{i}
"""


def one(args, directory, source, index):
    row, prior, theorem = stack.one(args, directory, source, index)
    raw = replay.read(directory / "web" / "app.wasm", 1 << 20)
    d.need(replay.sha(raw) == row["module_sha256"], "module drift")
    body = d.module(raw)
    altered = reach.change_once(raw, body, d.encode(d.mutate(d.expression(body))))
    d.need(replay.sha(altered) == row["mutation"]["module_sha256"], "mutation drift")
    changed_call = private_entry.observe(args, directory, raw, row)
    edits = controls(raw)
    for label, (_, candidate) in edits.items():
        try:
            private_entry.decode(candidate)
        except ValueError:
            continue
        raise ValueError(f"ineffective control: {label}")
    row["module_bytes"] = len(raw)
    literal = None
    if args.bind_source:
        literal = replay.read(directory / "source.spx", 16384)
        d.need(replay.sha(literal) == row["source_sha256"], "literal source drift")
    row["module_refusals"] = {
        name: replay.sha(data) for name, (_, data) in edits.items()
    }
    return (
        row,
        prior,
        theorem,
        module_proof(index, raw, altered, changed_call, row, edits, literal),
    )


def inventory_check(text, count, bind_source):
    head, sep, tail = text.partition("'SelectorRoundTrip.parse_encode'")
    stack.inventory_check(head, count)
    text = sep + tail
    for theorem in ("parse_encode", "returns"):
        proof = re.match(
            rf"'SelectorRoundTrip\.{theorem}' depends on axioms: \[(.*?)\]\s*",
            text,
            re.S,
        )
        d.need(
            proof is not None
            and all(
                name.strip() in {"propext", "Classical.choice", "Quot.sound"}
                for name in proof.group(1).split(",")
            ),
            "unexpected round trip proof inventory",
        )
        text = text[proof.end() :]
    for i in range(count):
        match = re.match(
            rf"'FreshModule\.Case{i}\.returns' depends on axioms: \[(.*?)\]\s*",
            text,
            re.S,
        )
        d.need(match is not None, "missing module theorem inventory")
        for axiom in (p.strip() for p in match.group(1).split(",")):
            d.need(
                axiom in {"propext", "Classical.choice", "Quot.sound"}
                or re.fullmatch(
                    rf"FreshStack\.case{i}\._native\.bv_decide\.ax_\d+_\d+",
                    axiom,
                ),
                "unexpected Lean axiom: " + axiom,
            )
        text = text[match.end() :]
        expected = ["privateEntry", "privateStatus", "translation"]
        if bind_source:
            expected.append("sourceResult")
        for theorem in expected:
            entry = re.match(
                rf"'FreshModule\.Case{i}\.{theorem}' (?:depends on axioms: \[(.*?)\]|does not depend on any axioms)\s*",
                text,
                re.S,
            )
            d.need(entry is not None, f"missing {theorem} theorem inventory")
            if entry.group(1):
                d.need(
                    all(
                        name.strip() in {"propext", "Classical.choice", "Quot.sound"}
                        for name in entry.group(1).split(",")
                    ),
                    f"unexpected {theorem} axiom",
                )
            text = text[entry.end() :]
    d.need(not text.strip(), "unexpected Lean output")


def check_lean(work, lean):
    run = subprocess.run(
        [lean, "-j1", "Proof.lean"],
        cwd=work,
        capture_output=True,
        timeout=180,
        env={
            "PATH": "/usr/bin:/bin",
            "LC_ALL": "C",
            "HOME": str(work),
            "TMPDIR": str(work),
        },
    )
    if run.returncode or run.stderr:
        detail = run.stderr or run.stdout
        pos = max(0, detail.find(b"error:") - 40)
        raise ValueError(f"Lean failed ({run.returncode}): {detail[pos : pos + 950]!r}")
    d.need(len(run.stdout) <= 8 << 20, "Lean output too large")
    return run.stdout.decode()


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "helper", "lean", "node", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--source", type=Path, action="append")
    parser.add_argument(
        "--bind-source",
        action="store_true",
        help="also require the exact canonical selector source projection",
    )
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    args.bind_source = args.bind_source or not args.source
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
                "module_replay.py",
                "private_entry.py",
                "observe_entry.mjs",
                "Module.lean",
                "Status.lean",
                "RoundTrip.lean",
                "Translation.lean",
                "Source.lean",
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
    reference = HERE / "stack.json"
    if not args.source:
        files.append(reference)
    pins = [replay.filehash(p) for p in files]
    source_hashes = [replay.sha(replay.read(p, 262144)) for p in sources]
    with tempfile.TemporaryDirectory(dir=args.scratch, prefix="wasm-module-") as tmp:
        work = Path(tmp)
        rows, envelope, theorems, modules = [], [], [], []
        for i, source in enumerate(sources):
            row, prior, proof, module = one(args, work / str(i), source, i)
            rows.append(row)
            envelope.append(prior)
            theorems.append(proof)
            modules.append(module)
        if not args.source:
            baseline = replay.strict_json(replay.read(reference, 2 << 20))
            keys = (
                "source_sha256",
                "graph_sha256",
                "graph_ast_sha256",
                "module_sha256",
            )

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
            + "\n"
            + replay.read(HERE / "Module.lean", 262144).decode()
            + "\n"
            + replay.read(HERE / "Status.lean", 262144).decode()
            + "\n"
            + replay.read(HERE / "RoundTrip.lean", 262144).decode()
            + "\n"
            + replay.read(HERE / "Translation.lean", 262144).decode()
            + "\n"
            + replay.read(HERE / "Source.lean", 262144).decode()
            + "\n"
            + "\n".join(modules)
        )
        (work / "Proof.lean").write_text(lean_src)
        version = replay.command(work, args.lean, "--version").decode().strip()
        d.need(version.startswith("Lean (version 4.34.0,"), "unexpected Lean")
        inventory = check_lean(work, args.lean)
        inventory_check(inventory, len(rows), args.bind_source)
    d.need(
        pins == [replay.filehash(p) for p in files]
        and source_hashes == [replay.sha(replay.read(p, 262144)) for p in sources]
        and source_hashes == [r["source_sha256"] for r in rows],
        "input drift",
    )
    result = {
        "schema": "semaprax.wasm-selector-module.v3",
        "source_binding": "canonical-selector" if args.bind_source else "graph-only",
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
        print(f"wasm selector module refused: {error}", file=sys.stderr)
        sys.exit(2)
