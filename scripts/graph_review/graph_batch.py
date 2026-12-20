"""Private, one-request graph inventory from the selected compiler."""

import json
import subprocess
import tempfile
from types import MappingProxyType

import regression
import review
from regression import require

SCHEMA = "semaprax.graph-batch.v1"
MAX_INPUT = 8 << 20
MAX_REQUEST = 10 << 20
MAX_RESPONSE = 32 << 20


def request(sources):
    require(
        type(sources) in (tuple, list) and 1 <= len(sources) <= 16, "graph batch size"
    )
    require(
        all(type(s) is bytes and len(s) <= review.MAX_SOURCE for s in sources)
        and sum(map(len, sources)) <= MAX_INPUT,
        "graph source limit",
    )
    data = review.encode([s.decode("utf-8") for s in sources])
    require(len(data) <= MAX_REQUEST, "graph request limit")
    return data


def stamp(path):
    stat = path.stat()
    return stat.st_dev, stat.st_ino, stat.st_size, stat.st_ctime_ns, stat.st_mtime_ns


def invoke(compiler, binary, wire):
    with (
        tempfile.TemporaryDirectory(prefix="spx-graphs-") as work,
        tempfile.TemporaryFile() as output,
        tempfile.TemporaryFile() as err,
    ):
        original = stamp(compiler)
        require(regression.file_digest(compiler) == binary, "compiler drift")
        proc = subprocess.run(
            [compiler, "graph", "--batch-json"],
            input=wire,
            cwd=work,
            env={"LC_ALL": "C"},
            stdout=output,
            stderr=err,
            timeout=60,
        )
        require(stamp(compiler) == original, "compiler changed during review")
        err.seek(0)
        require(proc.returncode == 0 and not err.read(1), "graph batch refused")
        output.seek(0)
        return output.read(MAX_RESPONSE + 1)


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate graph field")
        result[key] = value
    return result


def invalid_number(_):
    raise ValueError("nonfinite graph number")


def decode(raw, wire, sources):
    require(
        len(raw) <= MAX_RESPONSE
        and raw.endswith(b"\n")
        and raw.count(b"\n") == 1
        and b"\r" not in raw,
        "graph response framing or limit",
    )
    doc = json.loads(
        raw.decode("utf-8"), object_pairs_hook=unique, parse_constant=invalid_number
    )
    require(
        type(doc) is dict
        and doc.keys() == {"schema", "request", "items"}
        and doc["schema"] == SCHEMA
        and doc["request"] == review.digest(wire)
        and type(doc["items"]) is list
        and len(doc["items"]) == len(sources),
        "graph response binding",
    )
    result = {}
    for i, (source, item) in enumerate(zip(sources, doc["items"], strict=True)):
        require(
            type(item) is dict
            and item.keys() == {"index", "source", "graph"}
            and type(item["index"]) is int
            and item["index"] == i
            and item["source"] == review.digest(source)
            and type(item["graph"]) is str,
            "graph item binding",
        )
        graph = item["graph"].encode()
        require(
            len(graph) <= review.MAX_GRAPH and graph.endswith(b"}\n"),
            "graph framing or limit",
        )
        parsed = json.loads(
            item["graph"], object_pairs_hook=unique, parse_constant=invalid_number
        )
        require(
            type(parsed) is dict and type(parsed.get("nodes")) is list,
            "invalid batch graph",
        )
        del parsed
        require(
            source not in result or result[source] == graph,
            "inconsistent duplicate graph",
        )
        result[source] = graph
    return result


class CompiledGraphs:
    """Only live invocation populates this inventory. Never load a receipt."""

    __slots__ = ("_compiler", "_binary", "_graphs")

    def __init__(self, compiler, sources, binary):
        wire = request(sources)
        raw = invoke(compiler, binary, wire)
        self._graphs = MappingProxyType(decode(raw, wire, sources))
        self._compiler = compiler
        self._binary = binary

    def take(self, compiler, binary, source):
        require(
            (compiler, binary) == (self._compiler, self._binary)
            and source in self._graphs,
            "unbound batch graph",
        )
        return self._graphs[source], self._binary
