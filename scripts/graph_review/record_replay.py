"""Replay a record witness through a checked private source wrapper."""

from pathlib import Path
import tempfile

import regression
import review

require = regression.require


def replay(compiler, binary, data, node, argument, *, phase, clause, overflow):
    require(
        isinstance(compiler, Path) and compiler.is_absolute(),
        "absolute compiler required",
    )
    require(regression.file_digest(compiler) == binary, "compiler changed")
    require(
        type(data) is bytes and 0 < len(data) <= review.MAX_SOURCE, "invalid source"
    )
    require(
        type(argument) is str and 0 < len(argument.encode()) <= 4096,
        "invalid record argument",
    )
    name = node["name"]
    require(
        type(name) is str and name.isascii() and name.isidentifier(),
        "invalid target name",
    )
    require(
        node["return_type_id"] in ("i64", "bool") and len(node["params"]) == 1,
        "invalid target signature",
    )
    suffix = review.digest(data + argument.encode())[7:23]
    selector = f"proof.record.replay.{suffix}"
    wrapper = (
        data
        + f'\n@id("{selector}") fn spxRecordReplay{suffix}() -> i64 {{ let ignored = {name}({argument}); 0 }}\n'.encode()
    )
    require(len(wrapper) <= review.MAX_SOURCE, "wrapper too large")
    wire, found_binary = review.compile_snapshot(compiler, wrapper)
    require(found_binary == binary, "compiler changed")
    graph = review.decode(wire)
    nodes = graph["nodes"]
    target = [n for n in nodes if n.get("id") == node["id"]]
    helper = [n for n in nodes if n.get("id") == selector]
    require(
        len(target) == len(helper) == 1
        and review.encode(target[0]) == review.encode(node),
        "wrapper changed target",
    )
    helper = helper[0]
    require(
        helper["params"] == [] and helper["return_type_id"] == "i64", "invalid wrapper"
    )
    calls, pending = [], [helper["body"]]
    while pending:
        item = pending.pop()
        if type(item) is dict:
            if item.get("kind") in ("call", "call_instance"):
                calls.append(item)
            pending.extend(item.values())
        elif type(item) is list:
            pending.extend(item)
    require(
        len(calls) == 1 and calls[0].get("callee") == node["id"], "invalid wrapper call"
    )
    require(
        len(calls[0]["args"]) == 1
        and calls[0]["args"][0].get("kind") == "construct_record",
        "invalid record literal",
    )
    # Reject executable expressions hidden inside the argument, including
    # arithmetic and arbitrary branches; a witness is data, not code.
    pending = [calls[0]["args"][0]]
    while pending:
        item = pending.pop()
        if type(item) is dict:
            kind = item.get("kind")
            require(
                kind is None
                or kind
                in (
                    "construct_record",
                    "construct_variant",
                    "bool",
                    "int",
                    "string",
                    "unary",
                ),
                "nonliteral argument",
            )
            if kind == "unary":
                require(
                    item.get("op") == "-"
                    and item.get("value", {}).get("kind") == "int",
                    "nonliteral negative",
                )
            pending.extend(item.values())
        elif type(item) is list:
            pending.extend(item)
    expected = regression.POST
    if overflow is not None:
        require(overflow in (1, 2, 3), "unrecognized arithmetic status")
        expected = {
            "kind": "failed",
            "status": {
                "schema": "semaprax.status.v1",
                "domain_id": "semaprax.arithmetic.v1",
                "code": overflow,
                "class": "arithmetic",
                "retryable": False,
            },
        }
    with tempfile.TemporaryDirectory(prefix="record-witness-") as directory:
        work = Path(directory)
        probe = work / "probe.spx"
        probe.write_bytes(wrapper)
        first = regression.evaluate(
            compiler, work, wrapper, {"revision": graph["revision"]}, helper, []
        )
        require(
            review.encode(first["outcome"]) == review.encode(expected),
            "witness did not reproduce",
        )
        code, trace = regression.run(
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
            code == 1
            and probe.read_bytes() == wrapper
            and regression.file_digest(compiler) == binary,
            "trace refused or changed",
        )
        value = review.decode(trace, regression.LIMIT)
        require(
            value["schema"] == "semaprax.contract-trace.v1"
            and value["source"]
            == regression.framed(b"semaprax.interpret.source.v1", wrapper)
            and value["revision"] == graph["revision"]
            and value["function"] == selector
            and value["dropped"] == 0
            and review.encode(value["outcome"]) == review.encode(expected),
            "trace binding drift",
        )
        events = []
        for stage in ("requires", "ensures"):
            if stage == "ensures" and phase == "body":
                break
            for check in node[stage + "_graph"]:
                target = check["id"] == clause and phase == stage
                outcome = ("aborted" if overflow else "failed") if target else "passed"
                events.append(
                    dict(
                        function=node["id"],
                        clause=check["id"],
                        phase=stage,
                        outcome=outcome,
                    )
                )
                if target:
                    break
            if phase == stage:
                break
        require(
            (phase == "body" or (events and events[-1]["outcome"] != "passed"))
            and review.encode(value["events"]) == review.encode(events),
            "wrong contract trace",
        )
        return dict(
            mode="interpreter_trace",
            phase=phase,
            clause=clause,
            status=first["outcome"]["status"],
            interpreter=first["interpreter"],
            trace=review.digest(trace),
            wrapper=review.digest(wrapper),
        )
