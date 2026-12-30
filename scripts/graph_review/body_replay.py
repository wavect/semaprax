"""Reproduce solver counterexamples using ordinary interpretation and clause traces."""

import json
from pathlib import Path
import tempfile

import impact
import regression
import review
from regression import require


def caller(source, node, args):
    """Trace accepts only zero-argument i64 roots. Use a private, fresh caller."""
    require(len(args) == len(node["params"]) <= 4, "argument count")
    for p, arg in zip(node["params"], args, strict=True):
        require(type(arg) is str and len(arg) <= 20, "argument spelling")
        if p["type_id"] == "bool":
            require(arg in ("true", "false"), "boolean argument")
        else:
            require(
                p["type_id"] == "i64"
                and str(int(arg)) == arg
                and -(1 << 63) <= int(arg) < (1 << 63),
                "integer argument",
            )
    name = node["name"]
    require(name.isidentifier() and name.isascii(), "unsupported callable spelling")
    call = f"{name}({', '.join(args)})"
    if node["return_type_id"] == "bool":
        call = "if " + call + " { 1 } else { 0 }"
    suffix = review.digest(source)[7:23]
    identity = f"proof.replay.{suffix}"
    addition = f'\n@id("{identity}") fn spxReplay{suffix}() -> i64 {{ {call} }}\n'
    return source + addition.encode(), identity


def check_trace(trace, source, revision, selector, node, item, outcome):
    require(
        trace["schema"] == "semaprax.contract-trace.v1"
        and trace["source"]
        == regression.framed(b"semaprax.interpret.source.v1", source)
        and trace["revision"] == revision
        and trace["function"] == selector
        and type(trace["dropped"]) is int
        and trace["dropped"] == 0
        and review.encode(trace["outcome"]) == review.encode(outcome),
        "trace binding drift",
    )
    expected = []
    phase = item["phase"]
    clause = None
    for part in ("requires", "ensures"):
        if part == "ensures" and phase == "body":
            break
        for index, predicate in enumerate(node[part + "_graph"]):
            result = "passed"
            if phase == part and index == item["index"]:
                clause = predicate["id"]
                result = "failed" if item["reason"] == "postcondition" else "aborted"
            expected.append(
                dict(
                    function=node["id"],
                    phase=part,
                    clause=predicate["id"],
                    outcome=result,
                )
            )
            if clause is not None:
                break
        if clause is not None:
            break
    require(
        (clause is not None or (phase == "body" and item["index"] == 0))
        and trace["events"] == expected,
        "interpreter selected a different obligation",
    )
    return clause


def replay(compiler, source, revision, binary, node, item, *, allow_bitwise=False):
    args = item["args"]
    wrapped, selector = caller(source, node, args)
    with tempfile.TemporaryDirectory(prefix="body-witness-") as directory:
        work = Path(directory)
        probe = work / "probe.spx"
        probe.write_bytes(source)
        first = regression.evaluate(
            compiler, work, source, {"revision": revision}, node, args
        )
        outcome = first["outcome"]
        if item["reason"] == "postcondition":
            require(
                item["phase"] == "ensures"
                and review.encode(outcome) == review.encode(regression.POST),
                "postcondition witness did not reproduce",
            )
        elif allow_bitwise and item["reason"] == "conversion":
            require(
                review.encode(outcome)
                == review.encode(
                    dict(
                        kind="failed",
                        status={
                            "schema": "semaprax.status.v1",
                            "domain_id": "semaprax.convert.v1",
                            "class": "adapter",
                            "code": 1,
                            "retryable": False,
                        },
                    )
                ),
                "shift count witness did not reproduce",
            )
        else:
            status = outcome.get("status", {})
            code = status.get("code")
            require(
                item["reason"] == "arithmetic"
                and outcome["kind"] == "failed"
                and status.get("domain_id") == "semaprax.arithmetic.v1"
                and status.get("class") == "arithmetic"
                and type(code) is int
                and 1 <= code <= 8,
                "arithmetic witness did not reproduce",
            )
        graph, tool = review.compile_snapshot(compiler, wrapped)
        require(tool == binary, "compiler changed")
        snapshot, nodes, _ = impact.checked(
            graph, wrapped, binary, allow_bitwise=allow_bitwise
        )
        require(
            selector in nodes
            and review.encode(nodes[node["id"]]) == review.encode(node),
            "trace caller changed target graph",
        )
        probe.write_bytes(wrapped)
        status, wire = regression.run(
            work,
            [
                compiler,
                "interpret",
                "probe.spx",
                "--function",
                selector,
                "--contract-trace",
            ],
        )
        require(
            status == 1 and probe.read_bytes() == wrapped, "trace refused or changed"
        )
        clause = check_trace(
            json.loads(wire),
            wrapped,
            snapshot["revision"],
            selector,
            node,
            item,
            outcome,
        )
        return dict(
            interpreter=first["interpreter"],
            trace=review.digest(wire),
            clause=clause,
            wrapper=review.digest(wrapped),
            status=outcome["status"],
        )
