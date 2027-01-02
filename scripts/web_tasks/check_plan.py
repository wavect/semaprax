"""Focused graph rejection checks using one real compiler graph."""
import argparse
from copy import deepcopy
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from generate import (GenerateError, PlanError, bind_tasks, parse_json, plan,
                      run_compiler, wasm_exports)


def rejects(check, *args):
    try:
        check(*args)
    except (PlanError, GenerateError):
        return
    raise AssertionError(f"{check.__name__} accepted an invalid input")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    compiler = parser.parse_args().compiler.resolve(strict=True)
    entry = HERE / "fixtures/success/src/app.spx"
    graph = parse_json(run_compiler(compiler, ["graph", str(entry)], entry.parent), "graph")
    expected = [
        {"name": "countdown", "args": [{"constant": "2000000"}]},
        {"name": "countdown", "args": [{"constant": "2000002"}]},
        {"name": "combine", "args": [{"task": 0}, {"task": 1}]},
        {"name": "combine", "args": [{"task": 2}, {"constant": "41"}]},
    ]
    if plan(graph) != {"tasks": expected, "join": 3}:
        raise AssertionError("incorrect arguments, edges or join")
    rejects(plan, dict(graph, permits=["network.http"]))
    rejects(plan, dict(graph, schema="other"))
    rejects(bind_tasks, graph, {}, {})
    rejects(wasm_exports, b"\0asm\x01\0\0\0\x05\x01\x00")
    for field in ("dependencies", "callee", "id"):
        other = deepcopy(graph)
        node = next(n for n in other["nodes"] if n.get("id") == other["entrypoint"])
        node["task_scopes"][0]["tasks"][2][field] = [] if field == "dependencies" else "wrong"
        rejects(plan, other)
    print("checked diamond and seven refusals")


if __name__ == "__main__":
    main()
