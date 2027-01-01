#!/usr/bin/env python3
"""Opt-in ownership regression: nested partial moves, early return and refusals."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from application_workload import file_digest, run  # noqa: E402

FIXTURES = HERE / "ownership"
# settle(true) is 7, settle(false) is 7 * 10 + 5 and discard is 0.
EXPECTED = b"82\n"
LEFT = ("audit.envelope.left", "audit.leaf.payload")
RIGHT = ("audit.envelope.right", "audit.leaf.payload")
TRAILING = ("audit.envelope.trailing",)
# Canonical runtime order is the reverse of declaration order.
ORDER = [TRAILING, RIGHT, LEFT]
MOVE = "consume(packet.left.payload)"
REFUSALS = (
    (
        "reuse.spx",
        "SPX-O109",
        "let again = inspect(packet);",
        "`packet.left.payload` was moved here",
    ),
    (
        "branch_reuse.spx",
        "SPX-O110",
        "let again = consume(packet.left.payload);",
        "`packet.left.payload` is moved here on one path",
    ),
)
# One envelope owns three buffers. A limit of two must refuse, and a limit of
# three must survive repeated calls, so live entries cannot accumulate.
NODE_PROBE = """import { readFileSync } from "node:fs";
import { instantiateBytes } from "./site/semaprax.js";
const bytes = readFileSync("site/app.wasm");
let refused = false;
try {
  const tight = await instantiateBytes(bytes, { maxOwnedByteEntries: 2 });
  tight.instance.exports.semaprax_main();
} catch (error) {
  refused = String(error).includes("live entry limit exceeded");
}
if (!refused) throw Error("two live entries were not refused");
const { instance } = await instantiateBytes(bytes, { maxOwnedByteEntries: 3 });
let value;
for (let i = 0; i < 4; i += 1) {
  value = instance.exports.semaprax_main();
  if (value !== 82n) throw Error(`unexpected value ${value}`);
}
console.log(String(value));
"""


def require(value, message):
    if not value:
        raise ValueError(message)


def command(label, args, work, code=0):
    row, out, err = run([str(arg) for arg in args], work, 120)
    detail = (err or out)[-2000:].decode("utf-8", "replace")
    require(row["exit"] == code, f"{label}: exit {row['exit']}: {detail}")
    return out


def finalizers(graph, identity):
    """Each exit's finalized paths, in plan order, per owning storage."""
    nodes = [
        node
        for node in graph["nodes"]
        if node.get("id") == identity and node.get("kind") == "function"
    ]
    require(len(nodes) == 1, f"{identity}: expected one function node")
    plan = nodes[0]["cleanup"]
    require(plan["kind"] == "cleanup_plan", f"{identity}: no cleanup plan")
    exits = []
    for target in plan["exits"]:
        actions = []
        for action in target["finalize_in_order"]:
            source = action["source"]
            require(action["lifecycle_id"] == "core.bytes.drop", "wrong lifecycle")
            require(source["storage"]["kind"] == "value", "wrong storage")
            actions.append((tuple(source["projections"]), action["guard_flag"]))
        exits.append((target["continuation"]["kind"], actions))
    return exits


def check_graph(compiler, source, work):
    graph = json.loads(command("graph", [compiler, "graph", source], work))
    plans = {name: finalizers(graph, name) for name in ("audit.discard", "audit.settle")}
    whole = list(zip(ORDER, [2, 1, 0]))
    require(plans["audit.discard"] == [("commit_result", whole)], "discard cleanup")
    # Both branches share a result exit. The guard for right is cleared
    # when the second call takes it. Left has already transferred on both.
    expected = [
        ("return_failure", whole[:2]),
        ("return_failure", whole[:1]),
        ("return_failure", whole[:1]),
        ("return_failure", whole[:1]),
        ("commit_result", whole[:2]),
    ]
    terminal = []
    for kind, actions in plans["audit.settle"]:
        if kind == "continue":
            require(not actions, "unexpected finalizer before exit")
        else:
            terminal.append((kind, actions))
    require(terminal == expected, f"settle cleanup: {terminal}")
    return plans


def check_refusal(compiler, fixture, work):
    name, code, use, label = fixture
    lines = (FIXTURES / name).read_text().splitlines()
    (work / name).write_bytes((FIXTURES / name).read_bytes())
    out = command(name, [compiler, "check", name, "--json"], work, code=1)
    rows = [json.loads(line) for line in out.splitlines()]
    errors = [row for row in rows if row.get("severity") == "error"]
    require(len(errors) == 1, f"{name}: expected one error, got {errors}")
    error = errors[0]
    require(error["code"] == code, f"{name}: got {error['code']}, expected {code}")
    use_line = next(i for i, text in enumerate(lines, 1) if text.strip() == use)
    move_line = next(i for i, text in enumerate(lines, 1) if MOVE in text)
    require(error["location"]["line"] == use_line, f"{name}: wrong conflicting use")
    related = [(item["line"], item["label"]) for item in error.get("related", [])]
    require(related == [(move_line, label)], f"{name}: wrong transfer {related}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--node", type=Path, required=True)
    args = parser.parse_args()
    compiler = args.compiler.resolve(strict=True)
    node = args.node.resolve(strict=True)
    scratch = args.scratch.resolve(strict=True)
    require(
        scratch.is_dir() and not any(scratch.iterdir()),
        "scratch must be an empty directory",
    )
    pins = {"compiler": file_digest(compiler), "node": file_digest(node)}
    passed = []
    with tempfile.TemporaryDirectory(prefix="ownership-", dir=scratch) as name:
        work = Path(name)
        for fixture in REFUSALS:
            check_refusal(compiler, fixture, work)
            passed.append(f"refusal:{fixture[1]}")

        for source in ("authored.spx", "formatted.spx"):
            (work / source).write_bytes((FIXTURES / "valid.spx").read_bytes())
        command("fmt", [compiler, "fmt", "formatted.spx"], work)
        command("fmt --check", [compiler, "fmt", "formatted.spx", "--check"], work)
        authored = check_graph(compiler, "authored.spx", work)
        formatted = check_graph(compiler, "formatted.spx", work)
        require(authored == formatted, "formatting changed the cleanup schedule")
        passed += ["format_roundtrip", "graph_cleanup_order"]

        for source in ("authored.spx", "formatted.spx"):
            out = command("interpreter", [compiler, "run", source], work)
            require(out == EXPECTED, f"interpreter: {source} returned {out!r}")
        passed.append("interpreter")
        out = command("native", [compiler, "run", "formatted.spx", "--native"], work)
        require(out == EXPECTED, f"native: returned {out!r}")
        passed.append("native")

        build = [compiler, "build", "formatted.spx", "--target", "web", "-o", "site"]
        command("wasm build", build, work)
        (work / "package.json").write_text('{"type":"module"}\n')
        (work / "probe.mjs").write_text(NODE_PROBE)
        out = command("wasm", [node, "probe.mjs"], work)
        require(out == EXPECTED, f"wasm: returned {out!r}")
        passed.append("wasm_bounded_live_entries")
    require(
        pins == {"compiler": file_digest(compiler), "node": file_digest(node)},
        "tool changed during the run",
    )
    report = {"schema": "semaprax.ownership-workload.v1", "tools": pins}
    print(json.dumps({**report, "passed": passed}, sort_keys=True))


if __name__ == "__main__":
    try:
        main()
    except (
        OSError,
        ValueError,
        KeyError,
        StopIteration,
        subprocess.SubprocessError,
    ) as error:
        print(f"ownership check failed: {error!r}", file=sys.stderr)
        sys.exit(1)
