"""Prove the two host continuations on freshly emitted selector modules."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from module_replay import DARWIN, arr, check_lean, d, private_entry, reach, replay  # noqa: E402

LEAN_FILES = (
    HERE / "Reachable.lean",
    DARWIN / "GraphExpr.lean",
    *(
        HERE / (name + ".lean")
        for name in (
            "WasmExpr",
            "Stack",
            "Module",
            "Status",
            "RoundTrip",
            "Translation",
            "Source",
            "Host",
        )
    ),
)
SCRIPT = HERE / "observe_entry.mjs"
CORPUS = HERE / "module.json"
KEYS = ("source_sha256", "cli_graph_sha256", "graph_ast_sha256", "module_sha256")


def inventory_check(text, count):
    names = [
        "Reachable.reset_call_returns",
        "Reachable.decoded_reset_call_returns",
        "SelectorRoundTrip.parse_encode",
        "SelectorRoundTrip.returns",
        "SelectorHost.guard_bytes",
        "SelectorHost.decoded_of_translation",
        "SelectorHost.refused",
        "SelectorHost.undecodable",
        "SelectorHost.bound",
    ] + [f"HostCase{i}.terminal" for i in range(count)]
    for name in names:
        entry = re.match(
            rf"'{re.escape(name)}' (?:depends on axioms: \[([^\]]+)\]|does not depend on any axioms)\s*",
            text,
        )
        d.need(entry is not None, f"missing proof inventory for {name}")
        if entry.group(1):
            for axiom in entry.group(1).split(","):
                d.need(
                    axiom.strip() in {"propext", "Classical.choice", "Quot.sound"},
                    f"unexpected axiom in {name}",
                )
        text = text[entry.end() :]
    d.need(not text.strip(), "unexpected Lean output")


def expected_rows(value, site):
    rows = private_entry.expected_rows(value, 18)
    for row in rows:
        if row["mode"] == "throw":
            continue
        depth = row["before"]
        if site == "caller" and 256 <= depth < 0xFFFFFFFE:
            # The caller continues into a helper whose guard also fires.
            row["events"].append([18, depth + 2])
            row["after"] = depth + 2
        elif (site == "caller" and depth == 0xFFFFFFFE) or (
            site == "helper" and depth == 255
        ):
            # A wrapping helper increment or the missing helper trap lets
            # both exits run despite the recorded import.
            row.update(after=depth, answer=value, outcome="returned")
    return rows


def validate(observed):
    # Reuse the original probe's three file slots without changing that replay.
    slots = {"entry": "original", "mutant": "caller", "status": "helper"}
    d.need(type(observed) is dict and observed.keys() == slots.keys(), "probe slots")
    result = {}
    for slot, site in slots.items():
        rows = observed[slot]
        d.need(type(rows) is list and rows and type(rows[0]) is dict, "probe rows")
        if slot == "entry":
            value = rows[0].get("answer")
            d.need(value in {str(n) for n in range(64)}, "entry answer")
        d.need(
            json.dumps(rows, sort_keys=True)
            == json.dumps(expected_rows(value, site), sort_keys=True),
            f"{site} host trace drift",
        )
        result[site] = rows
    return result


def nop(raw, offset):
    d.need(raw[offset - 6 : offset + 2] == d.PRE[16:], "guard location")
    edited = raw[:offset] + b"\x01" + raw[offset + 1 :]
    try:
        private_entry.decode(edited)
    except ValueError:
        return edited
    raise ValueError("nop escaped decoder")


def proof(i, source, raw, expression, args, value, caller, helper):
    a, b = args
    return f"""
namespace HostCase{i}
set_option maxRecDepth 8192
set_option maxHeartbeats 1500000
def source : SelectorModule.Bytes := {arr(source)}
def file : SelectorModule.Bytes := {arr(raw)}
def graph : GraphExpr.Expr := {expression}
theorem terminal (mode : SelectorHost.Response) (depth : BitVec 32) :
    SelectorHost.run file mode depth =
      some (SelectorHost.expected (GraphExpr.evaluate graph {a} {b}) mode depth) :=
  SelectorHost.bound source file graph {a} {b} (by decide) mode depth
#print axioms terminal
example : GraphExpr.evaluate graph {a} {b} = {value} := by decide
example : SelectorSource.accepts (source ++ [10]) file graph {a} {b} = false := by decide
def callerNop := file.set {caller} 1
def helperNop := file.set {helper} 1
example : SelectorHost.decoded callerNop = false ∧
          SelectorSource.accepts source callerNop graph {a} {b} = false := by decide
example : SelectorHost.decoded helperNop = false ∧
          SelectorSource.accepts source helperNop graph {a} {b} = false := by decide
example (mode : SelectorHost.Response) (depth : BitVec 32) :
    SelectorHost.run callerNop mode depth = none :=
  SelectorHost.refused callerNop mode depth (by decide)
example : (SelectorModule.extract helperNop).isSome = true := by decide
example (mode : SelectorHost.Response) (depth : BitVec 32) :
    SelectorHost.run helperNop mode depth = none :=
  SelectorHost.undecodable helperNop mode depth (by decide)
end HostCase{i}
"""


def one(args, directory, source, index, reference):
    directory.mkdir()
    src = replay.read(source, 16384)
    (directory / "source.spx").write_bytes(src)
    cli = replay.command(directory, args.compiler, "graph", "source.spx")
    graph = replay.strict_json(cli)
    expression = replay.gr.lean(replay.gr.reify(graph))
    arguments = private_entry.graph_arguments(graph)
    replay.command(
        directory,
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
    module = directory / "web/app.wasm"
    raw = replay.read(module, 1 << 20)
    row = dict(
        zip(KEYS, map(replay.sha, (src, cli, expression.encode(), raw)), strict=True)
    )
    d.need(all(row[k] == reference[k] for k in KEYS), "selector corpus mismatch")
    caller = private_entry.bind(raw, arguments) + 22
    helper_body, _ = reach.bodies(raw)
    d.need(raw.count(helper_body) == 1, "ambiguous helper")
    helper = raw.index(helper_body) + 22
    mutants = {"mutant": nop(raw, caller), "status": nop(raw, helper)}
    probes = {"entry": raw, **mutants}
    for name, blob in probes.items():
        (directory / (name + ".wasm")).write_bytes(private_entry.expose(blob))
    (directory / SCRIPT.name).write_bytes(replay.read(SCRIPT, 65536))
    events = validate(
        replay.strict_json(replay.command(directory, args.node, SCRIPT.name))
    )
    d.need(
        replay.read(module, 1 << 20) == raw
        and replay.read(directory / "source.spx", 16384) == src,
        "artifact drift",
    )
    row.update(
        caller_nop_sha256=replay.sha(mutants["mutant"]),
        helper_nop_sha256=replay.sha(mutants["status"]),
        observations=events,
    )
    return row, proof(
        index,
        src,
        raw,
        expression,
        arguments,
        events["original"][0]["answer"],
        caller,
        helper,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "lean", "node", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    tools = [args.compiler, args.lean, args.node, Path(sys.executable)]
    d.need(
        all(p.is_absolute() for p in [*tools, args.scratch]), "absolute paths required"
    )
    sources = [DARWIN / "fixture-graph-parametric.spx"] + [
        DARWIN / "fixtures" / (name + ".spx")
        for name in ("min", "max", "choose", "bucket")
    ]
    files = [
        *tools,
        *sources,
        *LEAN_FILES,
        SCRIPT,
        CORPUS,
        DARWIN / "graph_reify.py",
        *(
            HERE / (name + ".py")
            for name in (
                "host_replay",
                "module_replay",
                "stack_replay",
                "reachable_replay",
                "replay",
                "private_entry",
                "decoder",
            )
        ),
    ]
    pins = [replay.filehash(p) for p in files]
    baseline = replay.strict_json(replay.read(CORPUS, 2 << 20))
    d.need(baseline["source_binding"] == "canonical-selector", "source profile")
    with tempfile.TemporaryDirectory(dir=args.scratch, prefix="wasm-host-") as tmp:
        work = Path(tmp)
        rows = []
        chunks = [replay.read(p, 262144).decode() for p in LEAN_FILES]
        for i, (src, ref) in enumerate(zip(sources, baseline["cases"], strict=True)):
            row, theorem = one(args, work / str(i), src, i, ref)
            rows.append(row)
            chunks.append(theorem)
        proof_src = "\n".join(chunks).encode()
        (work / "Proof.lean").write_bytes(proof_src)
        version = replay.command(work, args.lean, "--version").decode().strip()
        d.need(version.startswith("Lean (version 4.34.0,"), "unexpected Lean")
        inventory = check_lean(work, args.lean)
        inventory_check(inventory, len(rows))
    d.need(pins == [replay.filehash(p) for p in files], "input drift")
    result = {
        "schema": "semaprax.wasm-selector-host.v1",
        "cases": rows,
        "lean": {
            "version": version,
            "axioms": inventory,
            "proof_sha256": replay.sha(proof_src),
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
        print(f"wasm selector host refused: {error}", file=sys.stderr)
        sys.exit(2)
