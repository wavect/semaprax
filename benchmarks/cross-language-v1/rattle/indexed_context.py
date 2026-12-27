"""Measure Project context CLI frames on the Rattle shared-helper fixtures.

Capture uses a supplied binary. Recount never executes a recorded command and
requires only the pinned local tokenizers. Worker provenance requires separate
verification. The complete v1 reply is the oracle for the v2 projection. Neither
reply contains the entire semantic graph from which the CLI derives its digests.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
from contextlib import contextmanager
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from rattle.common import (EvidenceError, canonical, is_hex40, is_hex64, load,
                           parse, require, sha256)
from rattle.refresh import compiler_hash
from repair_context.common import CheckedFailure, PINNED_TOKENIZERS, TokenCounter, run

CONTROL = "4a8da9a041815140edcdd6348fca2569622a8005c6c336ee2a4c597b40f8c7c7"
SCHEMA = "semaprax.project-agent-context."
CAPTURE = "semaprax.indexed-context-capture.v1"
REPORT = "semaprax.indexed-context-cost.v1"
MAX_BYTES = 131072
COUNTS = (1, 16, 100)
TARGET = "clients.add"
ARMS = ("v1", "v2")
FIELDS = ("schema", "project_revision", "graph_revision", "context_revision",
          "target", "query", "nodes", "edges", "truncation", "frontier", "budget", "authority")


def projects():
    # The recovery frames contain the actual formatter output, not the initial
    # one-line fixture. No paths or commands are taken from the archive.
    archive, digest = load(HERE / "local-edit-tokens.json")
    require(digest == CONTROL, "source_control")
    output = {}
    for case in archive["cases"]:
        recovery = case["events"][-1]
        require(recovery["event"] == "recovery", "source_event")
        params = parse(recovery["full_request"]["frame"].encode())["params"]
        app, tests = params["sources"]
        require([app["path"], tests["path"]] == ["app.spx", "tests.spx"], "source_files")
        output[case["callers"]] = {"semaprax.toml": params["manifest"],
                                   "app.spx": app["source"], "tests.spx": tests["source"]}
    # Keep f0..f15 verbatim and the same ordered sum in main.
    full = output[100]["app.spx"]
    first = full.index('@id("clients.f16")')
    main = full[full.index('@id("clients.main")'):]
    calls = " + ".join(f"f{i}()" for i in range(100))
    require(main.count(calls) == 1, "main_shape")
    output[16] = dict(output[100])
    output[16]["app.spx"] = full[:first] + main.replace(calls, calls.split(" + f16()")[0])
    return output


def arguments(n, arm, manifest=False):
    selector = f"clients{n}" + ("/semaprax.toml" if manifest else "")
    return ["context", selector, TARGET, "--direction", "reverse", "--depth", "1",
            "--max-nodes", str(n + 1), "--max-bytes", str(MAX_BYTES)] + (
                ["--indexed"] if arm == "v2" else [])


def wire(value):
    # Preserve the projection's exact member order, including nested objects.
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode() + b"\n"


def expand(indexed):
    first = {}
    for i, row in enumerate(indexed["nodes"]):
        require(type(row) is list and len(row) == 7, "node_shape")
        first.setdefault((row[0], row[3]), i)

    def endpoint(ref):
        if type(ref) is int:
            require(0 <= ref < len(indexed["nodes"]), "node_range")
            node = indexed["nodes"][ref]
            pair = (node[0], node[3])
            require(first[pair] == ref, "not_first_node")
            return pair
        require(type(ref) is list and len(ref) == 2 and all(type(x) is str for x in ref)
                and tuple(ref) not in first, "inline_endpoint")
        return ref

    edges = []
    for row in indexed["edges"]:
        require(type(row) is list and len(row) == 5, "edge_shape")
        kind, left, right, site, expr = row
        caller, source = endpoint(left)
        target, path = endpoint(right)
        edges.append([kind, caller, target, source, path, site, expr])
    return dict(indexed, schema=SCHEMA + "v1", edges=edges)


def verify(n, frames):
    docs = {}
    for arm in ARMS:
        raw = frames[arm].encode()
        require(len(raw) <= MAX_BYTES + 1 and raw.endswith(b"\n") and raw.count(b"\n") == 1,
                "frame_boundary", arm)
        doc = docs[arm] = parse(raw)
        require(tuple(doc) == FIELDS and doc["schema"] == SCHEMA + arm
                and doc["authority"] is False and wire(doc) == raw, "wire", arm)
        for key in FIELDS[1:4]:
            digest = doc[key]
            require(digest.startswith("sha256:") and is_hex64(digest[7:]), "revision", key)
    require(wire(expand(docs["v2"])) == frames["v1"].encode(), "not_lossless")
    v1 = docs["v1"]
    callers = sorted(f"clients.f{i}" for i in range(n))
    nodes = [[identity, "declaration", "function", "app.spx", "clients.app",
              int(i != 0), ["reverse" if i else "root"]]
             for i, identity in enumerate([TARGET, *callers])]
    expected = dict(target=[TARGET, "function", "app.spx", "clients.app"],
                    query=["reverse", 1, MAX_BYTES, n + 1, 16 * 1024 * 1024],
                    nodes=nodes, budget=[n + 1, n, 1],
                    truncation=dict(truncated=True, reasons=["max_depth"],
                                    omitted_known_nodes=1, deferred_known_nodes=0),
                    frontier=[dict(kind="declaration", id="clients.main",
                                   minimum_depth=2, reached_by=["reverse"])])
    for key, value in expected.items():
        require(canonical(v1[key]) == canonical(value), "unexpected_context", f"{n}/{key}")
    require(sorted(row[1] for row in v1["edges"]) == callers, "caller_coverage")
    for kind, _, target, src, dst, site, expr in v1["edges"]:
        require((kind, target, src, dst, site) == ("call", TARGET, "app.spx", "app.spx", "body")
                and type(expr) is str and expr, "call_edge")
    return {key: v1[key] for key in FIELDS[1:4]}


@contextmanager
def scratch_directory(scratch):
    # repair_context.run uses temporary files for both bounded streams. Restore
    # the caller's cache location before the optional in-process token recount.
    previous, env = tempfile.tempdir, os.environ.get("TMPDIR")
    with tempfile.TemporaryDirectory(dir=scratch, prefix="context-") as tmp:
        try:
            tempfile.tempdir = os.environ["TMPDIR"] = tmp
            yield Path(tmp)
        finally:
            tempfile.tempdir = previous
            if env is None:
                os.environ.pop("TMPDIR", None)
            else:
                os.environ["TMPDIR"] = env


def capture(compiler, revision, scratch):
    require(compiler.is_absolute() and scratch.is_absolute() and scratch.is_dir()
            and is_hex40(revision), "capture_arguments")
    compiler = compiler.resolve(strict=True)
    identity = compiler_hash(compiler)
    sources = projects()
    cases = []
    with scratch_directory(scratch) as cwd:
        for n in COUNTS:
            root = cwd / f"clients{n}"
            root.mkdir()
            for name, text in sources[n].items():
                (root / name).write_bytes(text.encode())
            frames = {}
            for arm in ARMS:
                for manifest in (False, True):
                    args = arguments(n, arm, manifest)
                    result = run([str(compiler), *args], cwd, timeout=120, max_stdout=MAX_BYTES + 1)
                    require(result.status == 0 and not result.stderr, "cli_failure",
                            f"{args!r}: status {result.status}, {result.stderr[:512]!r}")
                    require(all((root / k).read_bytes() == v.encode() for k, v in sources[n].items()),
                            "input_changed")
                    text = result.stdout.decode()
                    require(frames.setdefault(arm, text) == text, "manifest_directory_disagreement")
            cases.append(case(n, sources[n], frames))
    require(compiler_hash(compiler) == identity, "compiler_changed")
    return dict(schema=CAPTURE, compiler_sha256=identity, supplied_revision=revision,
                fixture_sha256=CONTROL, cases=cases, authority=False)


def case(n, files, frames):
    return dict(callers=n, files=files, revisions=verify(n, frames),
                commands={arm: [arguments(n, arm, m) for m in (False, True)] for arm in ARMS},
                stdout=frames, stdout_sha256={k: sha256(frames[k].encode()) for k in ARMS})


def recount(record):
    require(record["schema"] == CAPTURE and record["authority"] is False
            and is_hex64(record["compiler_sha256"]) and is_hex40(record["supplied_revision"])
            and record["fixture_sha256"] == CONTROL, "capture_identity")
    sources = projects()
    cases = []
    for n, item in zip(COUNTS, record["cases"], strict=True):
        require(set(item["stdout"]) == set(ARMS), "arm_set")
        expected = case(n, sources[n], item["stdout"])
        require(canonical(item) == canonical(expected), "capture_drift", str(n))
        cases.append(expected)
    counter = TokenCounter()
    identities = {name: counter.identity(name) for name in PINNED_TOKENIZERS}

    def cost(raw):
        return dict(bytes=len(raw), **{name: counter.count(raw, name) for name in identities})

    def compare(pair):
        a, b = pair["v1"], pair["v2"]
        return dict(**pair, saved={key: a[key] - b[key] for key in a})

    rows = []
    for item in cases:
        commands, replies, total = {}, {}, {}
        for arm in ARMS:
            commands[arm] = cost(("semaprax " + " ".join(item["commands"][arm][0]) + "\n").encode())
            replies[arm] = cost(item["stdout"][arm].encode())
            total[arm] = {key: commands[arm][key] + replies[arm][key] for key in commands[arm]}
        rows.append(dict(callers=item["callers"], reply=compare(replies),
                         command=compare(commands), sum_of_frames=compare(total)))
    return dict(schema=REPORT, capture=record,
                capture_sha256=sha256(canonical(record)), tokenizers=identities, rows=rows,
                scope="CLI stdout including LF. Directory query spelled semaprax plus argv and LF, "
                      "counted separately. Manifest parity control and local fixture setup excluded. "
                      "Signed savings are v1 minus v2. Offline proxies only, no billed usage.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--compiler", type=Path)
    source.add_argument("--recount", type=Path)
    parser.add_argument("--revision", help="full source commit supplied by the builder")
    parser.add_argument("--scratch", type=Path)
    parser.add_argument("--capture-only", action="store_true")
    args = parser.parse_args()
    if args.recount:
        if args.revision or args.scratch or args.capture_only:
            parser.error("--recount takes no capture arguments")
        record, digest = load(args.recount)
        require(sha256(canonical(record)) == digest, "noncanonical_archive")
        if record["schema"] == REPORT:
            verified = canonical(recount(record["capture"]))
            require(sha256(verified) == digest, "report_drift")
            sys.stdout.buffer.write(verified)
            return
    else:
        if not args.revision or not args.scratch:
            parser.error("capture requires --revision and --scratch")
        record = capture(args.compiler, args.revision, args.scratch)
    sys.stdout.buffer.write(canonical(record if args.capture_only else recount(record)))


if __name__ == "__main__":
    try:
        main()
    except (CheckedFailure, EvidenceError, OSError, TypeError, KeyError, ValueError, IndexError,
            AttributeError) as error:
        sys.exit(f"indexed context refused: {error}")
