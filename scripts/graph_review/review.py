"""Read-only review of the static call inventory in one checked module."""

import argparse
import base64
from collections import Counter, deque
from contextvars import ContextVar
import hashlib
import json
import math
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import threading

if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
from clauses import review_clauses  # noqa: E402
from divisors import review_divisors  # noqa: E402

MAX_SOURCE = 1 << 20
MAX_GRAPH = 16 << 20
MAX_REPORT = 4 << 20
MAX_FUNCTIONS = 4096
MAX_DEPTH = 256
MAX_JSON_DEPTH = 1024
VECTOR_BUILTINS = frozenset(
    {
        "core.vec.with-capacity",
        "core.vec.push",
        "core.vec.len",
        "core.vec.get",
        "core.vec.set",
        "core.num.i64_from_usize",
    }
)
BITWISE_BUILTINS = frozenset(
    {
        "core.num.i64_min",
        "core.num.i64_max",
        "core.num.i64_abs",
        "core.num.i64_bit_and",
        "core.num.i64_bit_or",
        "core.num.i64_bit_xor",
        "core.num.i64_bit_not",
        "core.num.i64_shl",
        "core.num.i64_shr",
        "core.num.i64_ushr",
    }
)
RANK = ("impossible-admission", "restrictive-postcondition", "no-op", "unexamined")


# Bound only while one incremental session runs a batch or pins its tools.
# Ordinary snapshots and independent receipt replay keep streaming SHA-256.
_tool_reads = ContextVar("preview_tool_reads", default=None)
_preview_worker = ContextVar("preview_worker", default=None)
# Set once by bundle_loader before the embedded entry module runs.
_bundle = None


def _file_digest(path):
    with path.open("rb") as stream:
        scope = _tool_reads.get()
        if scope is not None:
            return scope.digest(path, stream)
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def encode(value):
    return (
        json.dumps(
            value,
            sort_keys=True,
            ensure_ascii=False,
            allow_nan=False,
            separators=(",", ":"),
        )
        + "\n"
    ).encode()


def _unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON key")
        result[key] = value
    return result


def _finite(token):
    value = float(token)
    if not math.isfinite(value):
        raise ValueError("nonfinite graph number")
    return value


def decode(data, limit=MAX_GRAPH):
    """Decode bounded UTF-8 bytes without collapsing distinct input fields."""
    if type(data) is not bytes or len(data) > limit:
        raise ValueError("graph input exceeds limit or is not bytes")
    try:
        doc = json.loads(
            data.decode("utf-8"),
            object_pairs_hook=_unique,
            parse_constant=_finite,
            parse_float=_finite,
        )
    except RecursionError as exc:
        raise ValueError("graph nesting exceeds limit") from exc
    # UTF-8 itself cannot contain surrogates. Only JSON escapes can
    # introduce them, including in unused metadata or object keys.
    escaped = b"\\u" in data
    # Keep one iterator per open container, even for wide arrays. Some
    # Python builds accept nesting well past the normal recursion limit.
    stack = [iter((doc,))]
    while stack:
        for item in stack[-1]:
            if type(item) is dict:
                if escaped:
                    for key in item:
                        key.encode("utf-8")
                stack.append(iter(item.values()))
                break
            if type(item) is list:
                stack.append(iter(item))
                break
            if escaped and type(item) is str:
                item.encode("utf-8")
        else:
            stack.pop()
        if len(stack) > MAX_JSON_DEPTH + 1:
            raise ValueError("graph nesting exceeds limit")
    return doc


def read(path, limit):
    if not path.is_file():
        raise ValueError("expected a regular file")
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    if len(data) > limit:
        raise ValueError("input exceeds limit")
    return data


def run_child(command, *, cwd, output, timeout):
    """Run one bounded child and return its exit code without polling.

    subprocess.run with a timeout sleeps between checks for up to 50 ms. Block
    in the kernel instead and let a timer enforce the deadline.
    """
    expired = threading.Event()
    finished = threading.Event()
    with subprocess.Popen(
        command,
        cwd=cwd,
        env={"LC_ALL": "C"},
        stdin=subprocess.DEVNULL,
        stdout=output,
        stderr=subprocess.DEVNULL,
    ) as process:

        def stop():
            if not finished.is_set() and process.poll() is None:
                expired.set()
                try:
                    process.kill()
                except ProcessLookupError:
                    pass

        timer = threading.Timer(timeout, stop)
        timer.daemon = True
        started = False
        try:
            timer.start()
            started = True
            code = process.wait()
        except BaseException:
            try:
                process.kill()
            except ProcessLookupError:
                pass
            raise
        finally:
            finished.set()
            timer.cancel()
            if started:
                timer.join()
    if expired.is_set():
        raise subprocess.TimeoutExpired(command, timeout)
    return code


def compile_snapshot(compiler, source, expected_compiler=None):
    """Run only the caller's compiler, with an immutable input copy and no project lookup."""
    if not compiler.is_absolute() or not compiler.is_file():
        raise ValueError("supply an absolute compiler path")
    if len(source) > MAX_SOURCE:
        raise ValueError("source exceeds limit")
    original = compiler.stat()
    binary = _file_digest(compiler)
    if expected_compiler is not None and binary != expected_compiler:
        raise ValueError("compiler drift")
    worker = _preview_worker.get()
    if worker is not None:
        data = worker.graph(compiler, binary, source)
    else:
        with (
            tempfile.TemporaryDirectory(prefix="spx-review-") as work,
            tempfile.TemporaryFile() as output,
        ):
            (Path(work) / "snapshot.spx").write_bytes(source)
            if run_child(
                [compiler, "graph", "snapshot.spx"],
                cwd=work,
                output=output,
                timeout=60,
            ):
                raise ValueError(
                    "graph refused input; run semaprax check for diagnostics"
                )
            output.seek(0)
            data = output.read(MAX_GRAPH + 1)
    after = compiler.stat()
    if (
        (original.st_dev, original.st_ino, original.st_size)
        != (after.st_dev, after.st_ino, after.st_size)
        or original.st_ctime_ns != after.st_ctime_ns
        or original.st_mtime_ns != after.st_mtime_ns
    ):
        raise ValueError("compiler changed during review")
    if len(data) > MAX_GRAPH:
        raise ValueError("graph exceeds limit")
    return data, binary


def names(node, key):
    values = node.get(key)
    if not isinstance(values, list) or not all(
        isinstance(v, str) and v for v in values
    ):
        raise ValueError("invalid " + key)
    if len(set(values)) != len(values):
        raise ValueError("duplicate " + key)
    return sorted(values)


def _functions(graph):
    if (
        not isinstance(graph, dict)
        or graph.get("schema")
        not in ("semaprax.graph.v10", "semaprax.graph.v15", "semaprax.graph.v81")
        or graph.get("view") != {"kind": "module"}
        or not isinstance(graph.get("nodes"), list)
    ):
        raise ValueError("expected a single module graph v10, v15 or v81")
    vector_profile = graph["schema"] == "semaprax.graph.v81"
    if vector_profile and graph.get("base_schema") not in (
        "semaprax.graph.v17",
        "semaprax.graph.v23",
    ):
        raise ValueError("unsupported vector base schema")
    functions = {}
    for node in graph["nodes"]:
        if not isinstance(node, dict):
            raise ValueError("invalid graph node")
        if node.get("kind") != "function":
            continue
        key = node.get("id")
        if not isinstance(key, str) or not key or key in functions:
            raise ValueError("invalid or duplicate function id")
        if vector_profile and key in VECTOR_BUILTINS:
            raise ValueError("ambiguous builtin identity")
        functions[key] = node
    if len(functions) > MAX_FUNCTIONS:
        raise ValueError("too many functions")
    return functions


def inventory(graph, root):
    return _inventory(graph, root, _functions(graph))


def _inventory(graph, root, functions, *, allow_bitwise=False):
    vector_profile = graph["schema"] == "semaprax.graph.v81"
    if allow_bitwise and any(
        isinstance(node.get("id"), str) and node["id"] in BITWISE_BUILTINS
        for node in graph["nodes"]
    ):
        raise ValueError("ambiguous builtin identity")
    if root not in functions or functions[root].get("persistent") is not True:
        raise ValueError("expected a persistent function root")
    # Sorted neighbours and discovery on enqueue give a canonical shortest
    # witness even when two parents call the same function or recurse.
    pending = deque([(root, [root])])
    seen = {root}
    rows = []
    remaining = MAX_REPORT
    while pending:
        key, path = pending.popleft()
        node = functions[key]
        calls = names(node, "calls")
        row = dict(
            id=key,
            path=path,
            calls=calls,
            effects=names(node, "effects"),
            clauses=review_clauses(node),
            divisors=review_divisors(node, vector_profile=vector_profile),
            requires=len(node["requires_graph"]),
            ensures=len(node["ensures_graph"]),
        )
        if vector_profile:
            row["builtins"] = [callee for callee in calls if callee in VECTOR_BUILTINS]
        remaining -= len(encode(row))
        if remaining < 0:
            raise ValueError("review exceeds limit")
        rows.append(row)
        for target in calls:
            if (vector_profile and target in VECTOR_BUILTINS) or (
                allow_bitwise and target in BITWISE_BUILTINS
            ):
                continue
            if target not in functions:
                raise ValueError("unsupported call target")
            if target not in seen:
                if len(path) >= MAX_DEPTH:
                    raise ValueError("call witness exceeds limit")
                seen.add(target)
                pending.append((target, path + [target]))
    return rows


def review(data, source, binary, root):
    return checked_module(data, source, binary, root)[2]


def checked_module(
    data, source, binary, root, *, first_root=False, allow_bitwise=False
):
    """Keep the original graph and declaration index local to one review."""
    graph = decode(data)
    functions = _functions(graph)
    if first_root:
        if not functions:
            raise ValueError("module contains no functions")
        root = min(functions)
    rows = _inventory(graph, root, functions, allow_bitwise=allow_bitwise)
    revision = graph.get("revision")
    if not isinstance(revision, str) or not re.fullmatch(
        "sha256:[0-9a-f]{64}", revision
    ):
        raise ValueError("invalid graph revision")
    counts = Counter(c["finding"] for row in rows for c in row["clauses"])
    report = dict(
        schema="semaprax.graph-review.v1",
        authority="none",
        root=root,
        source=digest(source),
        compiler=binary,
        graph=digest(data),
        revision=revision,
        counts=dict(counts),
        divisor_sites=sum(len(row["divisors"]) for row in rows),
        functions=rows,
    )
    if len(encode(report)) > MAX_REPORT:
        raise ValueError("review exceeds limit")
    return graph, functions, report


def vector(counts):
    return [counts.get(key, 0) for key in RANK]


def pack_header(header):
    raw = bytes.fromhex(header["review"].removeprefix("sha256:"))
    key = base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")
    return [
        "sr1",
        "none",
        key,
        header["root"],
        header["omitted"],
        header["divisor_sites"],
        vector(header["counts"]),
        header["rows"],
    ]


def pack_row(item):
    return [
        item["path"],
        item["effects"],
        item["requires"],
        item["ensures"],
        item.get("divisor_sites", 0),
        vector(item["findings"]),
    ]


def compact(report, budget, packed=False):
    if not 0 < budget <= MAX_REPORT:
        raise ValueError("invalid byte budget")

    def priority(row):
        findings = [RANK.index(c["finding"]) * 2 for c in row["clauses"]]
        if row["divisors"]:
            findings.append(1)
        return (min(findings, default=2 * len(RANK)), len(row["path"]), row["id"])

    rows = sorted(report["functions"], key=priority)
    header = dict(
        schema="semaprax.review-brief.v1",
        authority="none",
        root=report["root"],
        review=digest(encode(report)),
        counts=report["counts"],
        divisor_sites=report["divisor_sites"],
        omitted=len(rows),
        rows=[],
    )

    def render():
        return encode(pack_header(header) if packed else header)

    if len(render()) > budget:
        raise ValueError("budget cannot fit review header")
    # Measure each whole row once, accounting for array commas and changes
    # in decimal width of the exact omitted count. Emit a priority prefix.
    used = len(render())
    for row in rows:
        item = {key: row[key] for key in ("path", "effects", "requires", "ensures")}
        if row["divisors"]:
            item["divisor_sites"] = len(row["divisors"])
        item["findings"] = dict(Counter(c["finding"] for c in row["clauses"]))
        if packed:
            item = pack_row(item)
        omitted = header["omitted"]
        used += (
            len(encode(item))
            - 1
            + bool(header["rows"])
            + len(str(omitted - 1))
            - len(str(omitted))
        )
        if used > budget:
            break
        header["rows"].append(item)
        header["omitted"] -= 1
    return render()


def generate(compiler, path, root, budget=None, packed=False):
    if packed and budget is None:
        raise ValueError("--packed requires --max-bytes")
    source = read(path, MAX_SOURCE)
    data, binary = compile_snapshot(compiler, source)
    report = review(data, source, binary, root)
    result = encode(report) if budget is None else compact(report, budget, packed)
    if read(path, MAX_SOURCE) != source:
        raise ValueError("source changed during review")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("source", type=Path)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--root", required=True)
    parser.add_argument(
        "--packed", action="store_true", help="use positional JSON with --max-bytes"
    )
    parser.add_argument("--max-bytes", type=int, help="emit a compact priority prefix")
    parser.add_argument(
        "--verify", type=Path, help="compare a prior report with fresh output"
    )
    args = parser.parse_args()
    try:
        # Never parse the handoff or take options from it.
        prior = read(args.verify, MAX_REPORT) if args.verify else None
        current = generate(
            args.compiler, args.source, args.root, args.max_bytes, args.packed
        )
        if prior is None:
            sys.stdout.buffer.write(current)
        elif prior != current:
            raise ValueError("review differs from live output")
        else:
            print("review reproduced")
    except (ValueError, OSError, subprocess.TimeoutExpired, RecursionError) as error:
        print(f"review refused: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
