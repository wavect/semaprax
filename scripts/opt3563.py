"""Replay inline source extraction and Graph v25 with a configured SDK builder.

TMPDIR and SEMAPRAX_INLINE_BUILDER must be absolute. Run from the checkout:
python3 scripts/opt3563.py /path/to/semaprax-inline /path/to/semaprax
"""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

EXAMPLES = Path(__file__).resolve().parents[1] / "examples/calculator-rust/inline-functions"


def executable(value):
    path = Path(value)
    if not path.is_absolute() or not path.is_file() or not os.access(path, os.X_OK):
        raise argparse.ArgumentTypeError("expected an absolute executable path")
    return path


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def objects(value):
    if isinstance(value, dict):
        yield value
        for child in value.values():
            yield from objects(child)
    elif isinstance(value, list):
        for child in value:
            yield from objects(child)


def check_graph(graph, effect, first, result):
    require(graph["schema"] == "semaprax.graph.v25" and graph["module"] == "inline.math",
            "wrong graph schema or module")
    nodes = {node["id"]: node for node in graph["nodes"]}
    interface, apply = nodes["math.host"], nodes["math.apply"]
    require(graph["permits"] == interface["permits"] == apply["effects"] == [effect],
            "wrong callback authority")
    ids = [first, "math.notify"]
    require(interface["imports"] == ids, "wrong interface imports")
    require(nodes[first]["failure"] == {
        "kind": "status", "domain_id": effect + ".v1", "normalization": "semaprax.status.v1",
    }, "wrong import status domain")
    require(nodes["math.notify"]["failure"] == {"kind": "infallible"}, "wrong notify policy")

    body = list(objects(apply["body"]))
    calls = [node for node in body if node.get("kind") == "native_rust_import_call"]
    require([call["import"] for call in calls] == ids, "wrong callback order or count")
    for call, ty in zip(calls, [result, "unit"]):
        declaration = nodes[call["import"]]
        require(declaration["native_rust"] and declaration["owner"] == "math.host"
                and declaration["effects"] == [effect], "wrong native import")
        require(declaration["result"]["type"] == call["result"] == call["type_id"] == ty,
                "wrong callback result type")
        arg, = call["args"]
        param, = declaration["parameters"]
        require(arg["type_id"] == param["type_id"] == "i64", "wrong callback argument type")

    branches = [node for node in body if node.get("kind") == "if"]
    nested = first == "math.record"
    require(len(branches) == (2 if nested else 0), "wrong branch count")
    if nested:
        outer, inner = branches
        require(calls[0] in objects(outer["else"]) and inner in objects(outer["else"])
                and calls[1] in objects(inner["then"]), "callback moved outside its branch")

    # Scalar callback failures belong to the declarations above. Cleanup
    # status sources instead identify each checked addition by expression ID.
    additions = [node["id"] for node in body if node.get("kind") == "binary" and node["op"] == "+"]
    sources = [entry["id"]["expression"] for entry in apply["cleanup"]["status_sources"]
               if entry["producer"]["kind"] == "checked_arithmetic"
               and entry["producer"]["operation"] == "add"
               and entry["id"]["lane"] == "operation_failure"]
    require(len(additions) == 1 + int(nested) and sorted(sources) == sorted(additions),
            "checked addition lost its status reference")


def replay(args, directory, name, effect, first, result):
    host = EXAMPLES / (name + ".rs")
    original = host.read_bytes()
    source = directory / (name + ".spx")
    try:
        projected = subprocess.check_output(
            [args.inline, "preview", "--source"], input=original, cwd=directory, timeout=30)
        require(b"crate::host" not in b"".join(projected.split()), "Rust binding in source")
        source.write_bytes(projected)
        graph = subprocess.check_output(
            [args.compiler, "graph", source], cwd=directory, timeout=30)
        require(source.read_bytes() == projected, "graph changed the projected bytes")
        check_graph(json.loads(graph), effect, first, result)
    finally:
        require(host.read_bytes() == original, "inline host changed")
    print(f"{name}: verified typed callbacks and checked additions in Graph v25")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inline", type=executable)
    parser.add_argument("compiler", type=executable)
    args = parser.parse_args()
    scratch = Path(os.environ.get("TMPDIR", ""))
    if not scratch.is_absolute() or not scratch.is_dir():
        parser.error("set TMPDIR to an absolute scratch directory on the SSD")
    if not Path(os.environ.get("SEMAPRAX_INLINE_BUILDER", "")).is_absolute():
        parser.error("set SEMAPRAX_INLINE_BUILDER to the absolute SDK builder path")
    with tempfile.TemporaryDirectory(prefix="opt3563-", dir=scratch) as root:
        replay(args, Path(root), "bound", "host.math", "math.twice", "i64")
        replay(args, Path(root), "branches", "host.events", "math.record", "unit")


if __name__ == "__main__":
    main()
