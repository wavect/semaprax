#!/usr/bin/env python3
"""Bounded, source-bound compiler-check and concrete assertion audit."""

import argparse
import json
from pathlib import Path
import selectors
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import audit_coverage as coverage  # noqa: E402

sys.path.insert(0, str(HERE.parent / "graph_review"))
import impact  # noqa: E402
import policy  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402
import run_impacted  # noqa: E402

MAX_OUTPUT = 4 << 20
MAX_CASES = 16
TIMEOUT = 60


def require(value, message):
    if not value:
        raise ValueError(message)


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate JSON key")
        result[key] = value
    return result


def parse_json(data):
    return json.loads(
        data,
        object_pairs_hook=unique,
        parse_constant=lambda _: (_ for _ in ()).throw(
            ValueError("invalid JSON constant")
        ),
    )


def run_command(args, work, limit=MAX_OUTPUT, *, env=None):
    """Drain both pipes with a single combined byte limit and a hard timeout."""
    child = subprocess.Popen(
        args,
        cwd=work,
        env={"LC_ALL": "C"} if env is None else env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    selector = selectors.DefaultSelector()
    buffers = {"out": bytearray(), "err": bytearray()}
    try:
        selector.register(child.stdout, selectors.EVENT_READ, "out")
        selector.register(child.stderr, selectors.EVENT_READ, "err")
        deadline = time.monotonic() + TIMEOUT
        while selector.get_map():
            remaining = deadline - time.monotonic()
            require(remaining > 0, "compiler timeout")
            for key, _ in selector.select(remaining):
                chunk = __import__("os").read(key.fileobj.fileno(), 65536)
                if not chunk:
                    selector.unregister(key.fileobj)
                else:
                    buffers[key.data].extend(chunk)
                    require(
                        sum(map(len, buffers.values())) <= limit,
                        "compiler output exceeds limit",
                    )
        remaining = deadline - time.monotonic()
        require(remaining > 0, "compiler timeout")
        code = child.wait(timeout=remaining)
        return code, bytes(buffers["out"]), bytes(buffers["err"])
    finally:
        selector.close()
        if child.poll() is None:
            child.kill()
        child.wait()
        child.stdout.close()
        child.stderr.close()


def check_output(code, data, err, source=None):
    require(
        code in (0, 1) and not err and data.endswith(b"\n"),
        "invalid check process result",
    )
    rows, footer = [], None
    for line in data.splitlines():
        require(line, "empty check line")
        item = parse_json(line.decode("utf-8"))
        require(type(item) is dict and footer is None, "invalid check row order")
        if "status" in item:
            require(
                set(item) == {"status", "path", "revision"}
                and item["status"] == "verified"
                and item["path"] == "probe.spx"
                and type(item["revision"]) is str
                and item["revision"],
                "invalid verified footer",
            )
            footer = item
        else:
            require(
                set(item) - {"related"}
                == {"code", "severity", "message", "path", "location", "help"}
                and type(item["code"]) is str
                and item["code"].startswith("SPX-")
                and item["severity"] in ("error", "warning")
                and type(item["message"]) is str
                and item["path"] in (None, "probe.spx")
                and (item["help"] is None or type(item["help"]) is str),
                "invalid diagnostic",
            )
            loc = item["location"]
            require(
                loc is None
                or (
                    type(loc) is dict
                    and set(loc) == {"line", "column", "start", "end"}
                    and all(
                        type(loc[k]) is int
                        and loc[k] >= (1 if k in ("line", "column") else 0)
                        for k in loc
                    )
                    and loc["start"] <= loc["end"]
                ),
                "invalid diagnostic location",
            )
            if loc is not None and source is not None:
                require(loc["end"] <= len(source), "diagnostic span outside source")
            rows.append(item)
    errors = sum(row["severity"] == "error" for row in rows)
    require(
        (code == 0 and footer is not None and errors == 0)
        or (code == 1 and footer is None and errors > 0),
        "contradictory check result",
    )
    return {
        "status": "accepted" if footer else "rejected",
        "revision": footer["revision"] if footer else None,
        "diagnostics": rows,
        "errors": errors,
        "warnings": len(rows) - errors,
    }


def inventory(data, source, compiler_hash, revision, details=False):
    graph = parse_json(data.decode("utf-8"))
    require(
        type(graph) is dict
        and graph.get("revision") == revision
        and type(graph.get("nodes")) is list,
        "graph revision mismatch",
    )
    functions = [
        node
        for node in graph["nodes"]
        if type(node) is dict and node.get("kind") == "function"
    ]
    if not functions:
        result = {
            "status": "incomplete",
            "reason": "no_ordinary_functions",
            "total": 0,
            "contracted": 0,
        }
        if details:
            result["functions"] = coverage.rows(graph, None)
        return result, {}
    try:
        root = min(n["id"] for n in functions)
        snapshot = policy.snapshot_module(data, source, compiler_hash, root, "any")
        nodes = {node["id"]: node for node in functions}
        rows = list(snapshot["functions"].values())
        result = {
            "status": "complete" if snapshot["complete"] else "incomplete",
            "total": snapshot["total"],
            "contracted": sum(bool(row["requires"] or row["ensures"]) for row in rows),
            "requires_contracts": sum(bool(row["requires"]) for row in rows),
            "ensures_contracts": sum(bool(row["ensures"]) for row in rows),
            "unsupported_kinds": snapshot["unsupported_kinds"],
            "graph": review.digest(data),
        }
        if details:
            result["functions"] = coverage.rows(graph, snapshot)
        return result, nodes
    except (ValueError, KeyError, TypeError, RecursionError):
        result = {
            "status": "incomplete",
            "reason": "unsupported_graph",
            "total": len(functions),
            "contracted": None,
            "graph": review.digest(data),
        }
        if details:
            result["functions"] = coverage.rows(graph, None)
        return result, {}


def evaluate(compiler, work, source, revision, node):
    """Authenticate a bounded interpreter response for one zero-argument root."""
    code, data, stderr = run_command(
        [str(compiler), "interpret", "probe.spx", "--function", node["id"]],
        work,
        regression.LIMIT,
    )
    require(
        code in (0, 1) and not stderr and data.endswith(b"\n"),
        "interpreter refused input",
    )
    envelope = parse_json(data.decode("utf-8"))
    _, sep, payload = data[:-2].partition(b'"payload":')
    require(
        sep
        and envelope["schema"] == "semaprax.interpret.v1"
        and len(payload) == envelope["bytes"]
        and envelope["digest"]
        == regression.framed(b"semaprax.interpret.payload.v1", payload),
        "interpreter envelope drift",
    )
    body = envelope["payload"]
    require(
        body["source"]["revision"] == revision
        and body["source"]["sha256"]
        == regression.framed(b"semaprax.interpret.source.v1", source)
        and body["function"] == {"stable_id": node["id"], "name": node["name"]}
        and body["arguments"] == [],
        "interpreter binding drift",
    )
    outcome = body["outcome"]
    if code == 0:
        require(
            outcome["kind"] == "returned" and outcome["type"] == node["return_type_id"],
            "missing return",
        )
    else:
        require(
            outcome["kind"] in ("failed", "fuel_exhausted", "call_depth_exceeded"),
            "missing failure",
        )
    require((work / "probe.spx").read_bytes() == source, "snapshot drift")
    return {
        "outcome": run_impacted.classify(outcome),
        "interpreter": review.digest(data),
        "detail": outcome,
    }


def overall(check, inv, cases, strict, requested=False):
    if check["status"] != "accepted":
        return "rejected"
    if requested and not cases:
        return "incomplete_or_failed"
    if strict and (
        inv["status"] != "complete"
        or ("functions" in inv and inv["functions"]["status"] != "complete")
        or not cases
        or any(x["outcome"] != "returned" for x in cases)
    ):
        return "incomplete_or_failed"
    if any(x["outcome"] not in ("returned", "not_run") for x in cases):
        return "incomplete_or_failed"
    return "observed"


def brief(report, budget):
    rows = report["cases"]["rows"]
    counts = {}
    for row in rows:
        counts[row["outcome"]] = counts.get(row["outcome"], 0) + 1
    result = {
        "schema": "semaprax.verification-audit-brief.v2"
        if report.get("schema") == "semaprax.verification-audit.v2"
        else "semaprax.verification-audit-brief.v1",
        "authority": "none",
        "full_sha256": review.digest(review.encode(report)),
        "decision": report["decision"],
        "check": report["check"]["status"],
        "errors": report["check"]["errors"],
        "warnings": report["check"]["warnings"],
        "inventory": report["inventory"]["status"],
        "contract_evidence": report["contract_evidence"],
        "cases": report["cases"]["status"],
        "case_counts": counts,
        "omitted": len(rows),
        "rows": [],
    }
    if "functions" in report["inventory"]:
        functions = report["inventory"]["functions"]
        result["functions"] = {
            "status": functions["status"],
            "counts": functions["counts"],
            "total": functions["total"],
            "omitted": functions["total"],
            "rows": [],
        }
    if "reached" in report:
        reached = report["reached"]
        result["reached"] = {
            key: reached[key]
            for key in ("status", "total_obligations", "passed_obligations")
        }
        result["reached"]["event_counts"] = reached["event_counts"]
        result["reached"]["omitted_cases"] = len(reached["rows"])
        result["reached"]["unobserved_count"] = len(reached["unobserved"])
    require(len(review.encode(result)) <= budget, "brief budget too small")
    for row in rows:
        result["rows"].append(row)
        result["omitted"] -= 1
        if len(review.encode(result)) > budget:
            result["rows"].pop()
            result["omitted"] += 1
            break
    if "functions" in result:
        for row in report["inventory"]["functions"]["rows"]:
            result["functions"]["rows"].append(row)
            result["functions"]["omitted"] -= 1
            if len(review.encode(result)) > budget:
                result["functions"]["rows"].pop()
                result["functions"]["omitted"] += 1
                break
    return review.encode(result)


def audit(
    compiler, source_path, roots_path, scratch, strict, functions=False, reached=False
):
    functions = functions or reached
    require(
        compiler.is_absolute()
        and source_path.is_absolute()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute paths and existing scratch required",
    )
    require(
        roots_path is None or roots_path.is_absolute(), "absolute roots path required"
    )
    source = review.read(source_path, review.MAX_SOURCE)
    roots_data = review.read(roots_path, impact.MAX_INVENTORY) if roots_path else None
    roots = impact.roots_from_bytes(roots_data) if roots_data is not None else []
    require(len(roots) <= MAX_CASES, "too many cases")
    compiler_hash = regression.file_digest(compiler)
    tool_paths = [
        Path(__file__).resolve(),
        *(
            Path(m.__file__).resolve()
            for m in (impact, policy, regression, review, run_impacted)
        ),
        Path(review.review_clauses.__code__.co_filename).resolve(),
        Path(review.review_divisors.__code__.co_filename).resolve(),
    ]
    if functions:
        tool_paths.append(Path(coverage.__file__).resolve())
    tools = {p.name: regression.file_digest(p) for p in tool_paths}

    def unchanged():
        require(
            review.read(source_path, review.MAX_SOURCE) == source
            and (
                roots_path is None
                or review.read(roots_path, impact.MAX_INVENTORY) == roots_data
            )
            and regression.file_digest(compiler) == compiler_hash
            and all(regression.file_digest(p) == tools[p.name] for p in tool_paths),
            "input or tool drift",
        )

    with tempfile.TemporaryDirectory(prefix="verification-audit-", dir=scratch) as name:
        work = Path(name)
        (work / "probe.spx").write_bytes(source)
        code, stdout, stderr = run_command(
            [str(compiler), "check", "probe.spx", "--json"], work
        )
        checked = check_output(code, stdout, stderr, source)
        inv = {"status": "not_run"}
        observations = []
        rows = [{"id": root, "outcome": "not_run"} for root in roots]
        if checked["status"] == "accepted":
            code, graph, stderr = run_command(
                [str(compiler), "graph", "probe.spx"], work, review.MAX_GRAPH
            )
            require(code == 0 and not stderr and graph.endswith(b"\n"), "graph failed")
            inv, nodes = inventory(
                graph, source, compiler_hash, checked["revision"], functions
            )
            graph_schema = parse_json(graph.decode("utf-8")).get("schema")
            rows = []
            for root in roots:
                unchanged()
                why = run_impacted.eligible(nodes, root)
                if graph_schema not in ("semaprax.graph.v10", "semaprax.graph.v15"):
                    why = "unsupported_interpreter_profile"
                if why is None:
                    try:
                        evidence = review.review(graph, source, compiler_hash, root)
                        require(
                            evidence["revision"] == checked["revision"]
                            and evidence["graph"] == inv["graph"],
                            "case graph mismatch",
                        )
                    except (ValueError, KeyError, TypeError, RecursionError):
                        why = "unsupported_call_tree"
                if why is not None:
                    rows.append({"id": root, "outcome": "unsupported", "reason": why})
                    continue
                result = evaluate(
                    compiler, work, source, checked["revision"], nodes[root]
                )
                if reached:
                    if nodes[root].get("return_type_id") != "i64":
                        observations.append(
                            {
                                "id": root,
                                "status": "unsupported",
                                "reason": "trace_requires_zero_argument_i64",
                            }
                        )
                    else:
                        trace_code, trace_data, trace_err = run_command(
                            [
                                str(compiler),
                                "interpret",
                                "probe.spx",
                                "--function",
                                root,
                                "--contract-trace",
                                "--max-bytes",
                                str(MAX_OUTPUT),
                            ],
                            work,
                        )
                        require(
                            not trace_err and trace_data.endswith(b"\n"),
                            "contract trace refused",
                        )
                        trace = coverage.trace(
                            parse_json(trace_data.decode("utf-8")),
                            regression.framed(b"semaprax.interpret.source.v1", source),
                            checked["revision"],
                            root,
                            nodes,
                            result["detail"],
                            trace_code,
                        )
                        observations.append(
                            {
                                "id": root,
                                "status": "complete"
                                if trace["dropped"] == 0
                                else "truncated",
                                "dropped": trace["dropped"],
                                "events": trace["events"],
                                "trace": review.digest(trace_data),
                            }
                        )
                rows.append({"id": root, **result})
            require((work / "probe.spx").read_bytes() == source, "snapshot drift")
        unchanged()
    case_status = (
        "not_requested"
        if roots_data is None
        else "not_run"
        if checked["status"] != "accepted"
        else "complete"
        if all(r["outcome"] == "returned" for r in rows) and rows
        else "incomplete_or_failed"
    )
    decision = overall(checked, inv, rows, strict, roots_data is not None)
    reached_report = None
    if reached:
        obligations = {
            (identity, phase, clause["id"])
            for identity, node in (
                nodes.items() if checked["status"] == "accepted" else []
            )
            for phase in ("requires", "ensures")
            for clause in node[phase + "_graph"]
        }
        passed = {
            (e["function"], e["phase"], e["clause"])
            for item in observations
            for e in item.get("events", [])
            if e["outcome"] == "passed"
        }
        failed = any(
            e["outcome"] != "passed"
            for item in observations
            for e in item.get("events", [])
        )
        complete = (
            inv["status"] == "complete"
            and bool(rows)
            and bool(obligations)
            and len(observations) == len(rows)
            and all(item["status"] == "complete" for item in observations)
            and all(row["outcome"] == "returned" for row in rows)
            and obligations <= passed
            and not failed
        )
        observed = {
            (e["function"], e["phase"], e["clause"])
            for item in observations
            for e in item.get("events", [])
        }
        counts = {"passed": 0, "failed": 0, "aborted": 0, "dropped": 0}
        for item in observations:
            counts["dropped"] += item.get("dropped", 0)
            for event in item.get("events", []):
                counts[event["outcome"]] += 1
        reached_report = {
            "status": "complete" if complete else "incomplete",
            "total_obligations": len(obligations),
            "event_counts": counts,
            "passed_obligations": len(obligations & passed),
            "unobserved": [
                dict(function=f, phase=p, clause=c)
                for f, p, c in sorted(obligations - observed)
            ],
            "rows": observations,
        }
        if strict and not complete and decision == "observed":
            decision = "incomplete_or_failed"
    contract_status = (
        "not_run"
        if checked["status"] != "accepted"
        else "incomplete"
        if inv["status"] != "complete"
        else "no_obligations"
        if inv["contracted"] == 0
        else "not_requested"
    )
    if reached and checked["status"] == "accepted":
        contract_status = (
            "observed" if reached_report["status"] == "complete" else "incomplete"
        )
    report = {
        "schema": "semaprax.verification-audit.v2"
        if functions
        else "semaprax.verification-audit.v1",
        "authority": "none",
        "source": review.digest(source),
        "compiler": compiler_hash,
        "tools": tools,
        "roots": None if roots_data is None else review.digest(roots_data),
        "strict": strict,
        "check": checked,
        "inventory": inv,
        "cases": {
            "status": case_status,
            "rows": rows,
            "model": "checked_interpreter_concrete_zero_argument_calls",
        },
        "contract_evidence": contract_status,
        "proof": "not_requested_or_established",
        "decision": decision,
    }
    if reached:
        report["reached"] = reached_report
    require(len(review.encode(report)) <= review.MAX_REPORT, "report exceeds limit")
    return report, 0 if decision == "observed" else 3


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for flag in ("compiler", "source", "scratch"):
        parser.add_argument("--" + flag, type=Path, required=True)
    parser.add_argument("--roots", type=Path)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument(
        "--functions",
        action="store_true",
        help="include per-function inventory evidence",
    )
    parser.add_argument(
        "--reached",
        action="store_true",
        help="observe bounded interpreter contract outcomes",
    )
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--brief", type=int)
    args = parser.parse_args()
    try:
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        report, status = audit(
            args.compiler,
            args.source,
            args.roots,
            args.scratch,
            args.strict,
            args.functions,
            args.reached,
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
        UnicodeError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"verification audit refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
