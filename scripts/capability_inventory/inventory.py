"""Read exact declared capability tokens from one fresh checked module graph."""

import argparse
import json
import re
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "graph_review"))
import regression  # noqa: E402
import review  # noqa: E402

SCHEMAS = {
    "semaprax.graph.v10",
    "semaprax.graph.v15",
    "semaprax.graph.v17",
    "semaprax.graph.v18",
    "semaprax.graph.v19",
    "semaprax.graph.v23",
}


def require(value, message):
    if not value:
        raise ValueError(message)


def names(obj, key):
    values = obj.get(key)
    require(
        type(values) is list
        and all(type(x) is str and x for x in values)
        and len(set(values)) == len(values),
        "invalid token inventory",
    )
    return sorted(values)


def build(data, source, binary):
    require(len(data) <= review.MAX_GRAPH, "graph exceeds limit")

    def unique(pairs):
        out = {}
        for key, value in pairs:
            require(key not in out, "duplicate graph key")
            out[key] = value
        return out

    graph = json.loads(
        data,
        object_pairs_hook=unique,
        parse_constant=lambda _: (_ for _ in ()).throw(
            ValueError("invalid JSON constant")
        ),
    )
    require(
        type(graph) is dict
        and graph.get("schema") in SCHEMAS
        and graph.get("view") == {"kind": "module"}
        and type(graph.get("nodes")) is list,
        "unsupported checked module graph",
    )
    require(
        type(graph.get("revision")) is str
        and re.fullmatch(r"sha256:[0-9a-f]{64}", graph["revision"]),
        "invalid revision",
    )
    nodes = graph["nodes"]
    require(len(nodes) <= review.MAX_FUNCTIONS, "node limit")
    permits = names(graph, "permits")
    entries, seen, unknown = [], set(), set()
    for node in nodes:
        require(
            type(node) is dict and type(node.get("kind")) is str, "invalid graph node"
        )
        kind = node["kind"]
        if kind in ("variant", "variant_case", "case_field", "record", "field"):
            continue
        if kind not in ("function", "interface", "import"):
            # Unexamined declarations do not become evidence of absent effects.
            unknown.add(kind)
            continue
        identity = node.get("id")
        require(
            type(identity) is str and identity and identity not in seen,
            "invalid identity",
        )
        seen.add(identity)
        entry = dict(kind=kind, id=identity, persistent=node.get("persistent") is True)
        if kind == "interface":
            entry.update(permits=names(node, "permits"), imports=names(node, "imports"))
        else:
            entry["effects"] = names(node, "effects")
            if kind == "import":
                require(
                    type(node.get("owner")) is str and node["owner"],
                    "invalid import owner",
                )
                entry.update(
                    owner=node["owner"],
                    required_authority=names(node, "required_authority"),
                )
        entries.append(entry)
    by_id = {row["id"]: row for row in entries}
    for row in entries:
        if row["kind"] == "interface":
            for ident in row["imports"]:
                require(
                    ident in by_id
                    and by_id[ident]["kind"] == "import"
                    and by_id[ident]["owner"] == row["id"],
                    "invalid interface import relation",
                )
        if row["kind"] == "import":
            require(
                row["owner"] in by_id
                and by_id[row["owner"]]["kind"] == "interface"
                and row["id"] in by_id[row["owner"]]["imports"],
                "unowned import",
            )
    entries.sort(key=lambda row: (row["kind"], row["id"]))
    report = dict(
        schema="semaprax.exact-capability-inventory.v1",
        authority="none",
        compiler=binary,
        source=review.digest(source),
        graph=review.digest(data),
        revision=graph["revision"],
        graph_schema=graph["schema"],
        module_permits=permits,
        entries=entries,
        complete=not unknown,
        unexamined_kinds=sorted(unknown),
        nonclaims=["no_aliasing", "no_grant", "no_runtime_enforcement"],
    )
    wire = review.encode(report)
    require(len(wire) <= review.MAX_REPORT, "report exceeds limit")
    return wire


def generate(compiler, source_path, scratch):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    source = review.read(source_path, review.MAX_SOURCE)
    binary = regression.file_digest(compiler)
    tool_paths = [
        Path(__file__).resolve(),
        Path(review.__file__).resolve(),
        Path(regression.__file__).resolve(),
    ]
    tool_hashes = {path.name: regression.file_digest(path) for path in tool_paths}
    previous = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        data, got = review.compile_snapshot(compiler, source)
        require(got == binary, "compiler drift")
        doc = json.loads(build(data, source, binary))
        doc["tools"] = tool_hashes
        wire = review.encode(doc)
        require(len(wire) <= review.MAX_REPORT, "report exceeds limit")
        again, got = review.compile_snapshot(compiler, source)
        require(got == binary and again == data, "checked graph drift")
    finally:
        tempfile.tempdir = previous
    require(
        source == review.read(source_path, review.MAX_SOURCE)
        and regression.file_digest(compiler) == binary
        and {path.name: regression.file_digest(path) for path in tool_paths}
        == tool_hashes,
        "input drift",
    )
    return wire


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--compiler", type=Path, required=True)
    p.add_argument("--source", type=Path, required=True)
    p.add_argument("--scratch", type=Path, required=True)
    p.add_argument("--verify", type=Path)
    a = p.parse_args()
    try:
        prior = review.read(a.verify, review.MAX_REPORT) if a.verify else None
        wire = generate(a.compiler, a.source, a.scratch)
        require(prior is None or prior == wire, "stale inventory receipt")
        sys.stdout.buffer.write(wire)
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"capability inventory refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
