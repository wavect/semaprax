"""Audit checked scalar bodies and optionally compare contracts with a reference."""

import argparse
import builtins
from collections import OrderedDict
import json
import importlib.metadata
from pathlib import Path
import subprocess
import sys
import tempfile

if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import against
import body_replay
import impact
import regression
import review
from regression import require

MAX_FUNCTIONS = 32
MAX_OBLIGATIONS = 128
MAX_CACHE_ENTRIES = 128
MAX_CACHE_BYTES = 1 << 20
EXIT = {"proved": 0, "refuted": 3, "incomplete": 4}


def tool_ids():
    # The supported Z3 wheel normally searches the working directory first.
    # Select the installed package's library directory for this CLI import.
    distribution = importlib.metadata.distribution("z3-solver")
    location = Path(distribution.locate_file("z3/lib")).resolve()
    require(location.is_dir(), "missing Z3 library directory")
    previous = getattr(builtins, "Z3_LIB_DIRS", None)
    try:
        builtins.Z3_LIB_DIRS = [str(location)]
        import z3
    finally:
        if previous is None:
            del builtins.Z3_LIB_DIRS
        else:
            builtins.Z3_LIB_DIRS = previous
    import body_proof
    import body_terms
    import call_eval
    import preview_worker

    tools = against.tool_ids()
    for path in (
        Path(__file__),
        Path(body_terms.__file__),
        Path(call_eval.__file__),
        Path(preview_worker.__file__),
        Path(body_proof.__file__),
        Path(body_replay.__file__),
        Path(regression.__file__),
    ):
        tools[path.name] = regression.file_digest(path.resolve())
    # The wheel searches multiple directories. Bind the actual loaded library
    # instead of assuming that it chose the adjacent bundled binary.
    function = z3.z3core.Z3_get_version.__defaults__[0].f
    library = Path(function._objects["0"]._name)
    root = Path(z3.__file__).resolve().parent
    require(
        library.is_absolute() and library.resolve().parent == location == root / "lib",
        "expected the bundled Z3 library",
    )
    reads = review._tool_reads.get()
    if getattr(reads, "batch", False):
        reads.select_library(library)
    files = sorted(root.glob("*.py"))
    require(0 < len(files) <= 64, "unexpected solver package")
    return dict(
        review=tools,
        python=regression.file_digest(Path(sys.executable)),
        solver=dict(
            version=z3.get_full_version(),
            package=distribution.version,
            bindings=review.digest(
                review.encode({p.name: regression.file_digest(p) for p in files})
            ),
            library=regression.file_digest(library),
        ),
    )


def snapshot(compiler, data):
    info, _, (_, nodes, _) = _snapshot(compiler, data)
    return info, nodes


def _snapshot(
    compiler, data, expected_compiler=None, *, graphs=None, allow_bitwise=False
):
    if graphs is not None:
        from graph_batch import CompiledGraphs

        require(
            type(graphs) is CompiledGraphs and expected_compiler is not None,
            "invalid batch graphs",
        )
        graph, binary = graphs.take(compiler, expected_compiler, data)
    elif expected_compiler is None:
        graph, binary = review.compile_snapshot(compiler, data)
    else:
        graph, binary = review.compile_snapshot(compiler, data, expected_compiler)
    info, nodes, extra = impact.checked(
        graph, data, binary, allow_bitwise=allow_bitwise
    )
    require(
        0 < len(nodes) <= MAX_FUNCTIONS and set(nodes) == set(info["functions"]),
        "invalid function inventory or module too large",
    )
    require(
        sum(
            2 + len(n["requires_graph"]) + len(n["ensures_graph"])
            for n in nodes.values()
        )
        <= MAX_OBLIGATIONS,
        "too many obligations",
    )
    return (
        dict(
            source=review.digest(data),
            graph=review.digest(graph),
            compiler=binary,
            revision=info["revision"],
            other=extra,
        ),
        graph,
        (info, nodes, extra),
    )


class _ProofCache:
    """One session's completed, independent scalar proofs. No receipt import."""

    def __init__(self):
        self.contracts = against._RowCache()
        self._rows = OrderedDict()
        self.bytes = self.graphs = self.proofs = self.hits = self.evictions = 0

    def clone(self):
        """Isolate LRU and counters while sharing immutable serialized rows."""
        clone = _ProofCache()
        clone.contracts = self.contracts.clone()
        clone._rows = self._rows.copy()
        clone.bytes, clone.graphs, clone.proofs = self.bytes, self.graphs, self.proofs
        clone.hits, clone.evictions = self.hits, self.evictions
        return clone

    def stats(self):
        return dict(
            contract_hits=self.contracts.hits,
            contract_bytes=self.contracts.bytes,
            graphs=self.graphs,
            proofs=self.proofs,
            hits=self.hits,
            evictions=self.evictions,
            entries=len(self._rows),
            bytes=self.bytes,
        )

    def prove(self, scope, identity, node):
        import body_proof

        # A checked call-free scalar function depends only on its own tree
        # and the module context. Never strip binder or expression IDs.
        independent = (
            node.get("persistent") is True
            and node.get("calls") == []
            and node.get("effects") == []
        )
        if independent:
            key = review.digest(review.encode([scope, identity, node])).encode("ascii")
            if key in self._rows:
                self.hits += 1
                self._rows.move_to_end(key)
                return json.loads(self._rows[key])

        self.proofs += 1
        row = body_proof.prove(node)
        if (
            independent
            and row["status"] == "proved"
            and all(item["status"] == "proved" for item in row["obligations"])
        ):
            wire = review.encode(row)
            size = len(key) + len(wire)
            if size <= MAX_CACHE_BYTES:
                while (
                    len(self._rows) >= MAX_CACHE_ENTRIES
                    or self.bytes + size > MAX_CACHE_BYTES
                ):
                    old, value = self._rows.popitem(last=False)
                    self.bytes -= len(old) + len(value)
                    self.evictions += 1
                self._rows[key] = wire
                self.bytes += size
        return row


def verdict(rows, comparison):
    statuses = {row["status"] for row in rows}
    relation = comparison["status"] if comparison else None
    if "refuted" in statuses or relation == "breaking":
        return "refuted"
    if statuses == {"proved"} and relation in (None, "compatible"):
        return "proved"
    return "incomplete"


def generate(compiler, source, baseline):
    report, _, _ = _generate(compiler, source, baseline)
    return report


def _generate(
    compiler,
    source,
    baseline,
    cache=None,
    *,
    session_compiler=None,
    session_tools=None,
    graphs=None,
    allow_bitwise=False,
):
    """Keep the original graph and its checked inventory for edit alignment."""
    require(
        (session_compiler is None and session_tools is None and graphs is None)
        or (
            session_compiler is not None
            and session_tools is not None
            and type(cache) is _ProofCache
            and baseline is None
        ),
        "invalid session compiler",
    )
    require(
        not allow_bitwise or (baseline is None and cache is None),
        "invalid bitwise profile",
    )
    tools = tool_ids() if session_tools is None else session_tools
    import body_proof

    data = review.read(source, review.MAX_SOURCE)
    info, raw, checked = (
        _snapshot(compiler, data, allow_bitwise=allow_bitwise)
        if session_compiler is None
        else _snapshot(compiler, data, session_compiler, graphs=graphs)
    )
    _, nodes, _ = checked
    if cache is not None:
        require(type(cache) is _ProofCache and baseline is None, "invalid body cache")
        cache.graphs += 1
        scope = review.digest(review.encode([tools, info["compiler"], info["other"]]))
    comparison = None
    reference = None
    if baseline:
        original = review.read(baseline, review.MAX_SOURCE)
        reference, old = snapshot(compiler, original)
        require(reference["compiler"] == info["compiler"], "compiler drift")
        comparison = against.compare(
            old, nodes, reference["other"] != info["other"], False
        )
    rows = []
    remaining = review.MAX_REPORT
    for identity, node in sorted(nodes.items()):
        row = (
            body_proof.prove(node, allow_bitwise=allow_bitwise)
            if cache is None
            else cache.prove(scope, identity, node)
        )
        expected = [("requires", i) for i in range(len(node["requires_graph"]))]
        expected += [("domain", 0), ("body", 0)]
        expected += [("ensures", i) for i in range(len(node["ensures_graph"]))]
        require(
            row["id"] == identity
            and [(o["phase"], o["index"]) for o in row["obligations"]] == expected,
            "partial proof inventory",
        )
        for item in row["obligations"]:
            if item["status"] == "refuted":
                item["replay"] = body_replay.replay(
                    compiler,
                    data,
                    info["revision"],
                    info["compiler"],
                    node,
                    item,
                    allow_bitwise=allow_bitwise,
                )
        remaining -= len(review.encode(row))
        require(remaining >= 0, "proof report too large")
        rows.append(row)
    require(
        (
            session_compiler is not None
            or regression.file_digest(compiler) == info["compiler"]
        )
        and (session_tools is not None or tool_ids() == tools),
        "tool drift",
    )
    require(
        review.read(source, review.MAX_SOURCE) == data
        and (not baseline or review.read(baseline, review.MAX_SOURCE) == original),
        "source drift",
    )
    report = dict(
        schema="semaprax.body-proof.v1",
        profile="pure-bool-i64.v1",
        authority="none",
        status=verdict(rows, comparison),
        rows=rows,
        baseline=reference,
        comparison=comparison,
        tools=tools,
        solver_limits=dict(
            timeout_ms=body_proof.TIMEOUT_MS, rlimit=body_proof.RESOURCE_LIMIT
        ),
        **info,
    )
    return report, raw, checked


def render(result, compact, budget, prior=None):
    raw = review.encode(result)
    require(len(raw) <= review.MAX_REPORT, "full report too large")
    require(prior is None or prior == raw, "stale receipt")
    wire = raw
    if compact:
        rows = [
            [
                r["id"],
                r["status"],
                [
                    [o[key] for key in ("phase", "index", "status", "reason", "args")]
                    for o in r["obligations"]
                ],
            ]
            for r in result["rows"]
        ]
        comparison = result["comparison"]
        if comparison:
            comparison = dict(
                status=comparison["status"],
                incomplete=comparison["incomplete"],
                rows=[against.packed(r) for r in comparison["rows"]],
            )
        wire = review.encode(
            dict(
                schema="semaprax.compact-body-proof.v1",
                receipt=review.digest(raw),
                status=result["status"],
                rows=rows,
                comparison=comparison,
            )
        )
    require(len(wire) <= budget <= review.MAX_REPORT, "response limit")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "baseline", "verify"):
        parser.add_argument(
            "--" + name, type=Path, required=name not in ("baseline", "verify")
        )
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "private absolute scratch required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result, _, _ = _generate(
            args.compiler,
            args.source,
            args.baseline,
            allow_bitwise=args.baseline is None,
        )
        wire = render(result, args.compact, args.max_bytes, prior)
        sys.stdout.buffer.write(wire)
        return EXIT[result["status"]]
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as exc:
        print(f"Body verification refused. {exc}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
