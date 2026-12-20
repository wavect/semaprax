#!/usr/bin/env python3
"""Read-only bounded operation-site evidence from a checked module graph."""

import argparse
from collections import deque
import json
import os
import re
import selectors
import time
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "graph_review"))
import regression  # noqa: E402
import review  # noqa: E402

# Closed compiler-versioned semantic operation profile. A count is an entry to
# one checked language operation, never a syscall, byte count, or runtime trace.
OPS = {
    "core.host.stdout-write": ("process.stdout.write",),
    "core.host.stdout-append": ("process.stdout.write",),
    "core.host.stderr-append": ("process.stderr.write",),
    "core.host.stderr-write": ("process.stderr.write",),
}
SCHEMAS = {
    "semaprax.graph.v10",
    "semaprax.graph.v15",
    "semaprax.graph.v17",
    "semaprax.graph.v18",
    "semaprax.graph.v19",
}
MAX_VISITS = 32768
MAX_DEPTH = 128
MAX_COUNT = 1_000_000
MAX_LIMITS = 256


def require(value, message):
    if not value:
        raise ValueError(message)


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate JSON key")
        result[key] = value
    return result


def parse(data):
    return json.loads(
        data,
        object_pairs_hook=unique,
        parse_constant=lambda _: (_ for _ in ()).throw(
            ValueError("invalid JSON constant")
        ),
    )


def limits_from_bytes(data):
    require(len(data) <= (1 << 20), "limits exceed size cap")
    obj = parse(data)
    require(
        type(obj) is dict and len(obj) <= MAX_LIMITS, "expected bounded limit object"
    )
    for key, value in obj.items():
        require(
            type(key) is str
            and 0 < len(key.encode()) <= 256
            and type(value) is int
            and 0 <= value <= MAX_COUNT,
            "invalid effect limit",
        )
    return dict(sorted(obj.items()))


def plus(*vectors):
    result = {}
    for vector in vectors:
        for name, count in vector.items():
            value = result.get(name, 0) + count
            if value > MAX_COUNT:
                raise Unknown("count_limit")
            result[name] = value
    return result


def maximum(left, right):
    return {
        key: max(left.get(key, 0), right.get(key, 0))
        for key in left.keys() | right.keys()
    }


class Unknown(Exception):
    pass


def build(data, source, binary, root):
    require(len(data) <= review.MAX_GRAPH, "graph exceeds limit")
    graph = parse(data)
    require(
        type(graph) is dict
        and graph.get("schema") in SCHEMAS
        and graph.get("view") == {"kind": "module"}
        and type(graph.get("nodes")) is list
        and type(graph.get("revision")) is str
        and re.fullmatch(r"sha256:[0-9a-f]{64}", graph["revision"]),
        "unsupported graph schema or view",
    )
    nodes, imports = {}, {}
    for node in graph["nodes"]:
        require(type(node) is dict, "invalid node")
        kind = node.get("kind")
        if kind in ("function", "import"):
            ident = node.get("id")
            require(
                type(ident) is str
                and ident
                and ident not in nodes
                and ident not in imports,
                "invalid or duplicate identity",
            )
            (nodes if kind == "function" else imports)[ident] = node
    require(
        len(nodes) <= review.MAX_FUNCTIONS
        and root in nodes
        and nodes[root].get("persistent") is True,
        "expected persistent root",
    )
    require(
        not ((nodes.keys() | imports.keys()) & OPS.keys()),
        "ambiguous intrinsic identity",
    )
    seen, functions, sites, problems = set(), [], [], set()
    queue = deque([(root, [root])])
    queued = {root}
    bodies = {}
    visits = 0
    all_ids = set()
    while queue:
        owner, path = queue.popleft()
        if owner in seen:
            continue
        seen.add(owner)
        require(len(path) <= MAX_DEPTH, "call path exceeds limit")
        node = nodes[owner]
        if node.get("persistent") is not True:
            problems.add("nonpersistent_function")
        try:
            effects = review.names(node, "effects")
        except (ValueError, KeyError, TypeError):
            raise ValueError("invalid declared effects")
        functions.append({"id": owner, "path": path, "declared_effects": effects})
        cleanup = node.get("cleanup")
        if (
            type(cleanup) is not dict
            or cleanup.get("kind") != "cleanup_plan"
            or cleanup.get("slots") != []
            or type(cleanup.get("exits")) is not list
            or any(
                type(x) is not dict or x.get("finalize_in_order") != []
                for x in cleanup["exits"]
            )
            or type(cleanup.get("entry_state")) is not dict
            or cleanup["entry_state"].get("live_owned_parameters") != []
            or cleanup["entry_state"].get("conditional_owned_parameters", []) != []
        ):
            problems.add("cleanup_not_admitted")
        edges = []

        def visit(expr, depth=0):
            nonlocal visits
            visits += 1
            require(
                visits <= MAX_VISITS and depth <= MAX_DEPTH,
                "expression budget exceeded",
            )
            require(
                type(expr) is dict
                and type(expr.get("kind")) is str
                and type(expr.get("id")) is str
                and expr["id"]
                and type(expr.get("type_id")) is str
                and type(expr.get("ownership_mode")) is str,
                "invalid expression",
            )
            require(expr["id"] not in all_ids, "duplicate expression identity")
            all_ids.add(expr["id"])
            kind = expr["kind"]
            if expr.get("ownership_mode") == "own":
                problems.add("owned_expression")

            def child(key):
                return visit(expr.get(key), depth + 1)

            if kind in ("int", "int32", "uint8", "usize", "bool", "place", "array_u8"):
                return ("pure",)
            if kind == "byte_view":
                if expr.get("operation") != "core.array-u8.as-slice":
                    problems.add("unsupported_byte_view")
                return ("pure",)
            if kind == "unary":
                return ("seq", [child("value")])
            if kind == "binary":
                left, right = child("left"), child("right")
                if expr.get("op") in ("&&", "||", None):
                    right = ("optional", right)
                return ("seq", [left, right])
            if kind == "if":
                return ("if", child("condition"), child("then"), child("else"))
            if kind == "block":
                statements = expr.get("statements")
                require(type(statements) is list, "invalid block statements")
                parts = []
                for statement in statements:
                    require(type(statement) is dict, "invalid statement")
                    st = statement.get("kind")
                    if st in ("let", "assign", "copy_discard"):
                        parts.append(visit(statement.get("value"), depth + 1))
                    elif st == "while":
                        problems.add("loop")
                        parts.extend(
                            [
                                visit(statement.get("condition"), depth + 1),
                                visit(statement.get("body"), depth + 1),
                            ]
                        )
                    else:
                        problems.add("unsupported_statement:" + str(st))
                parts.append(child("tail"))
                return ("seq", parts)
            if kind in ("call", "host_command_call", "native_rust_import_call"):
                args = expr.get("args")
                require(type(args) is list, "invalid operation arguments")
                parts = [visit(arg, depth + 1) for arg in args]
                target = (
                    expr.get("callee")
                    if kind == "call"
                    else expr.get("operation")
                    if kind == "host_command_call"
                    else expr.get("import")
                )
                require(type(target) is str and target, "invalid operation target")
                if kind == "call" and target in nodes:
                    edges.append(target)
                    return ("seq", parts + [("function", target)])
                known = OPS.get(target) if kind != "native_rust_import_call" else None
                declared = list(known) if known else None
                authority = None
                if target in imports:
                    declared = review.names(imports[target], "effects")
                    authority = review.names(imports[target], "required_authority")
                sites.append(
                    {
                        "owner": owner,
                        "expression": expr["id"],
                        "kind": kind,
                        "operation": target,
                        "required_effects": declared,
                        "required_authority": authority,
                    }
                )
                if known is None:
                    problems.add("unsupported_operation:" + target)
                    return ("seq", parts)
                if not set(known).issubset(effects):
                    problems.add("undeclared_operation_effect")
                return ("seq", parts + [("op", known)])
            problems.add("unsupported_expression:" + kind)
            return ("pure",)

        fragments = []
        for key in ("requires_graph", "ensures_graph"):
            require(type(node.get(key)) is list, "invalid contracts")
            for expr in node[key]:
                fragments.append(("optional", visit(expr)))
        fragments.append(visit(node.get("body")))
        bodies[owner] = ("seq", fragments)
        for target in sorted(set(edges)):
            if target not in queued:
                queued.add(target)
                queue.append((target, path + [target]))
    paths = {row["id"]: row["path"] for row in functions}
    for site in sites:
        site["path"] = paths[site["owner"]]
    sites.sort(key=lambda x: (x["owner"], x["expression"]))
    memo, active = {}, set()

    def function(identity, depth=0):
        if identity in active:
            raise Unknown("recursive_call")
        if depth > MAX_DEPTH:
            raise Unknown("call_depth")
        if identity in memo:
            return memo[identity]
        active.add(identity)
        try:
            memo[identity] = evaluate(bodies[identity], depth + 1)
            return memo[identity]
        finally:
            active.remove(identity)

    def evaluate(tree, depth):
        if depth > MAX_DEPTH:
            raise Unknown("evaluation_depth")
        # Pair a normal-return lower bound with a conservative prefix upper
        # bound. An optional path can contribute to the upper bound only.
        if tree[0] == "pure":
            return {}, {}
        if tree[0] == "op":
            entries = {effect: 1 for effect in tree[1]}
            return entries, entries
        if tree[0] == "function":
            return function(tree[1], depth + 1)
        if tree[0] == "optional":
            return {}, evaluate(tree[1], depth + 1)[1]
        if tree[0] == "seq":
            parts = [evaluate(x, depth + 1) for x in tree[1]]
            return plus(*(lo for lo, _ in parts)), plus(*(hi for _, hi in parts))
        if tree[0] == "if":
            cond_low, cond_high = evaluate(tree[1], depth + 1)
            a, b = evaluate(tree[2], depth + 1)
            c, d = evaluate(tree[3], depth + 1)
            common = {key: min(a[key], c[key]) for key in a.keys() & c.keys()}
            return plus(cond_low, common), plus(cond_high, maximum(b, d))
        raise Unknown("unsupported_model")

    counts = guaranteed = None
    if not problems:
        try:
            low, high = function(root)
            counts = dict(sorted(high.items()))
            guaranteed = dict(sorted(low.items()))
        except (Unknown, KeyError, RecursionError) as error:
            problems.add(str(error) or "unsupported_model")
    return {
        "schema": "semaprax.graph-effects.v1",
        "authority": "none",
        "runtime_enforcement": False,
        "source": review.digest(source),
        "compiler": binary,
        "graph": review.digest(data),
        "revision": graph["revision"],
        "root": root,
        "graph_schema": graph["schema"],
        "functions": functions,
        "sites": sites,
        "inventory_complete": not problems,
        "unknown": sorted(problems),
        "bound": {
            "model": "static_host_operation_entries_upper",
            "status": "known" if counts is not None else "unknown",
            "effects": counts,
            "normal_return_lower": guaranteed,
        },
    }


def decision(report, limits):
    bound = report["bound"]
    supported = {name for row in OPS.values() for name in row}
    result = []
    for name, limit in limits.items():
        upper = None
        status = "unknown"
        if bound["status"] == "known" and name in supported:
            upper = bound["effects"].get(name, 0)
            status = "within_static_limit" if upper <= limit else "above_static_limit"
        result.append(dict(effect=name, limit=limit, upper=upper, status=status))
    return result


def minimum_decision(report, minimums):
    supported = {name for row in OPS.values() for name in row}
    bound = report["bound"]
    rows = []
    for effect, minimum in minimums.items():
        lower = upper = None
        status = "unknown"
        if bound["status"] == "known" and effect in supported:
            lower = bound["normal_return_lower"].get(effect, 0)
            upper = bound["effects"].get(effect, 0)
            if lower >= minimum:
                status = "meets_static_minimum"
            elif upper < minimum:
                status = "impossible_static_minimum"
            else:
                status = "inconclusive"
        rows.append(
            dict(
                effect=effect, minimum=minimum, lower=lower, upper=upper, status=status
            )
        )
    return rows


def brief(report, budget):
    require(type(budget) is int and 0 < budget <= review.MAX_REPORT, "invalid budget")
    rows = report["sites"]
    result = {
        "schema": "semaprax.graph-effects-brief.v1",
        "authority": "none",
        "runtime_enforcement": False,
        "full_sha256": review.digest(review.encode(report)),
        "bound": report["bound"],
        "unknown": report["unknown"],
        "inventory_complete": report["inventory_complete"],
        "policy": report["policy"],
        "minimum_policy": report.get("minimum_policy", []),
        "site_total": len(rows),
        "omitted": len(rows),
        "sites": [],
    }
    size = len(review.encode(result))
    require(size <= budget, "budget cannot hold brief header")
    # Account for the shrinking omitted count and only encode each site once.
    for row in rows:
        remaining = result["omitted"] - 1
        size += len(review.encode(row)) - 1 + bool(result["sites"])
        size += len(str(remaining)) - len(str(remaining + 1))
        if size > budget:
            break
        result["sites"].append(row)
        result["omitted"] = remaining
    return review.encode(result)


def compiler_graph(compiler, source, scratch):
    with tempfile.TemporaryDirectory(prefix="graph-effects-", dir=scratch) as name:
        work = Path(name)
        (work / "probe.spx").write_bytes(source)
        child = subprocess.Popen(
            [str(compiler), "graph", "probe.spx"],
            cwd=work,
            env={"LC_ALL": "C"},
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        selector = selectors.DefaultSelector()
        streams = {"stdout": bytearray(), "stderr": bytearray()}
        try:
            selector.register(child.stdout, selectors.EVENT_READ, "stdout")
            selector.register(child.stderr, selectors.EVENT_READ, "stderr")
            deadline = time.monotonic() + 60
            while selector.get_map():
                remaining = deadline - time.monotonic()
                require(remaining > 0, "compiler timeout")
                for key, _ in selector.select(remaining):
                    chunk = os.read(key.fileobj.fileno(), 65536)
                    if not chunk:
                        selector.unregister(key.fileobj)
                    else:
                        streams[key.data].extend(chunk)
                        require(
                            len(streams["stdout"]) <= review.MAX_GRAPH
                            and len(streams["stderr"]) <= 65536,
                            "compiler output exceeds limit",
                        )
            remaining = deadline - time.monotonic()
            require(remaining > 0, "compiler timeout")
            status = child.wait(timeout=remaining)
            require(
                status == 0
                and not streams["stderr"]
                and streams["stdout"].endswith(b"\n"),
                "compiler graph refused",
            )
            require((work / "probe.spx").read_bytes() == source, "snapshot drift")
            return bytes(streams["stdout"])
        finally:
            selector.close()
            if child.poll() is None:
                child.kill()
            child.wait()
            child.stdout.close()
            child.stderr.close()


def generate(compiler, source_path, root, limits_path, scratch, minimums_path=None):
    require(
        all(p.is_absolute() for p in (compiler, source_path, scratch))
        and scratch.is_dir(),
        "absolute paths and scratch required",
    )
    require(type(root) is str and root, "root required")
    source = review.read(source_path, review.MAX_SOURCE)

    def policy_input(path):
        if path is None:
            return None, {}
        require(path.is_absolute(), "absolute policy path required")
        data = review.read(path, 1 << 20)
        pairs = limits_from_bytes(data)
        require(bool(pairs), "empty policy")
        return data, pairs

    limit_bytes, limits = policy_input(limits_path)
    min_bytes, minimums = policy_input(minimums_path)
    require(limits or minimums, "at least one effect limit or minimum required")
    require(
        all(minimums[k] <= limits[k] for k in minimums.keys() & limits.keys()),
        "minimum exceeds maximum",
    )
    binary = regression.file_digest(compiler)
    modules = [
        Path(__file__).resolve(),
        Path(review.__file__).resolve(),
        Path(regression.__file__).resolve(),
        Path(review.review_clauses.__code__.co_filename).resolve(),
        Path(review.review_divisors.__code__.co_filename).resolve(),
    ]
    tools = {p.name: regression.file_digest(p) for p in modules}
    data = compiler_graph(compiler, source, scratch)
    report = build(data, source, binary, root)
    report["tools"] = tools
    report["limits_sha256"] = (
        review.digest(limit_bytes) if limit_bytes is not None else None
    )
    report["minimums_sha256"] = (
        review.digest(min_bytes) if min_bytes is not None else None
    )
    report["minimum_policy"] = minimum_decision(report, minimums)
    report["policy"] = decision(report, limits)
    require(
        review.read(source_path, review.MAX_SOURCE) == source
        and policy_input(limits_path)[0] == limit_bytes
        and policy_input(minimums_path)[0] == min_bytes
        and regression.file_digest(compiler) == binary
        and all(regression.file_digest(p) == tools[p.name] for p in modules),
        "input or tool drift",
    )
    require(len(review.encode(report)) <= review.MAX_REPORT, "report exceeds limit")
    status = (
        0
        if all(row["status"] == "within_static_limit" for row in report["policy"])
        and all(
            row["status"] == "meets_static_minimum" for row in report["minimum_policy"]
        )
        and report["bound"]["status"] == "known"
        else 3
    )
    return report, status


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--limits", type=Path)
    parser.add_argument("--minimums", type=Path)
    parser.add_argument("--root", required=True)
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--brief", type=int)
    args = parser.parse_args()
    try:
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        report, status = generate(
            args.compiler,
            args.source,
            args.root,
            args.limits,
            args.scratch,
            args.minimums,
        )
        full = review.encode(report)
        require(prior is None or prior == full, "stale or different receipt")
        sys.stdout.buffer.write(
            full if args.brief is None else brief(report, args.brief)
        )
        return status
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"graph effects refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
