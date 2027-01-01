"""Bind call witnesses to bounded concrete execution and interpreter traces."""

import json
from pathlib import Path
import tempfile

import body_replay
import call_eval
import call_inventory
import regression
import review

require = regression.require


def check_trace(trace, source, revision, selector, expected):
    require(
        type(trace) is dict
        and set(trace)
        == {"schema", "source", "revision", "function", "dropped", "events", "outcome"}
        and trace["schema"] == "semaprax.contract-trace.v1"
        and trace["source"]
        == regression.framed(b"semaprax.interpret.source.v1", source)
        and trace["revision"] == revision
        and trace["function"] == selector
        and type(trace["dropped"]) is int
        and trace["dropped"] == 0
        and review.encode(trace["events"]) == review.encode(expected["events"])
        and review.encode(trace["outcome"]) == review.encode(expected["outcome"]),
        "trace binding drift",
    )


def checked_graph_only(info, nodes, root, item, *, variants=False):
    evidence, _ = _checked_graph(info, nodes, root, item, variants, None)
    return evidence


def _checked_graph(
    info, nodes, root, item, variants, profile, *, allow_bitwise=False, folds=None
):
    require(
        info["schema"]
        in (
            "semaprax.graph.v10",
            "semaprax.graph.v14",
            "semaprax.graph.v15",
            "semaprax.graph.v16",
            "semaprax.graph.v17",
            "semaprax.graph.v34",
        ),
        "unsupported graph schema",
    )
    if variants and allow_bitwise:
        require(
            info["schema"] in call_inventory.VARIANT_WORD_SCHEMAS,
            "invalid variant word profile",
        )
    if folds:
        import fold_replay

        require(
            not variants and profile is None and info["schema"] == "semaprax.graph.v15",
            "invalid fold replay",
        )
        worker = fold_replay.Evaluator(nodes, folds)
    elif profile is not None:
        require(profile.allow_bitwise == allow_bitwise, "invalid variant word profile")
        worker = profile.worker(nodes)
    elif allow_bitwise:
        worker = call_eval.BitwiseEvaluator(nodes)
    else:
        worker = call_eval.Evaluator(nodes)
    expected = call_eval.evaluate(nodes, root, item["args"], worker=worker)
    failure = expected["failure"]
    require(
        failure is not None and expected["outcome"]["kind"] == "failed",
        "witness did not fail",
    )
    require(item["status"] == "refuted", "witness is not refuted")
    phase, index = item["phase"], item["index"]
    require(
        phase in ("requires", "body", "ensures") and type(index) is int and index >= 0,
        "invalid obligation",
    )
    # A recursive frame shares the root's function and clause identities.
    # Only the outermost frame defines the obligation under examination.
    at_root = len(failure["stack"]) == 1
    require(
        not (
            at_root
            and failure["phase"] == "requires"
            and expected["outcome"]["status"]["domain_id"] == "semaprax.contract.v1"
        ),
        "false root precondition",
    )
    if phase == "body":
        require(index == 0 and item["clause"] is None, "invalid body obligation")
        require(
            not any(
                e["function"] == root and e["phase"] == "ensures"
                for e in worker.root_events
            ),
            "body obligation mismatch",
        )
        require(
            not at_root or failure["phase"] == "body",
            "body failure mismatch",
        )
        require(
            not any(
                e["function"] == root
                and e["phase"] == "requires"
                and e["outcome"] != "passed"
                for e in worker.root_events
            ),
            "body precondition failed",
        )
    else:
        clause_phase = phase
        clauses = nodes[root][clause_phase + "_graph"]
        require(
            index < len(clauses) and clauses[index]["id"] == item["clause"],
            "clause identity mismatch",
        )
        clause_id = clauses[index]["id"]
        matching = [
            e
            for e in worker.root_events
            if e["function"] == root
            and e["phase"] == clause_phase
            and e["clause"] == clause_id
        ]
        require(
            len(matching) == 1 and matching[0]["outcome"] in ("failed", "aborted"),
            "obligation mismatch",
        )
        if at_root:
            require(
                failure["phase"] == clause_phase and failure["index"] == index,
                "failure mismatch",
            )
        else:
            require(
                matching[0]["outcome"] == "aborted", "nested failure not propagated"
            )
    actual_clause = None
    if failure["phase"] != "body":
        actual_clause = nodes[failure["function"]][failure["phase"] + "_graph"][
            failure["index"]
        ]["id"]
    evidence = dict(
        mode="checked_graph_only",
        failure=failure,
        status=expected["outcome"]["status"],
        clause=actual_clause,
        events=review.digest(review.encode(expected["events"])),
        outcome=review.digest(review.encode(expected["outcome"])),
    )
    return evidence, expected


def replay(
    compiler,
    source,
    info,
    nodes,
    root,
    item,
    *,
    variants=False,
    profile=None,
    allow_bitwise=False,
    folds=None,
):
    evidence, expected = _checked_graph(
        info,
        nodes,
        root,
        item,
        variants,
        profile,
        allow_bitwise=allow_bitwise,
        folds=folds,
    )
    evidence.pop("mode")
    node = nodes[root]
    structured = profile is not None and profile.structured(node)
    caller = profile.caller if structured else body_replay.caller
    wrapped, selector = caller(source, node, item["args"])
    generic = "template" in node
    if generic:
        types = node.get("type_arguments")
        require(type(types) is list and 0 < len(types) <= 4, "invalid type arguments")
        names = [call_inventory.scalar(t) for t in types]
        suffix = wrapped[len(source) :]
        old = (node["name"] + "(").encode()
        require(suffix.count(old) == 1, "ambiguous wrapper call")
        wrapped = source + suffix.replace(
            old, (node["name"] + "<" + ", ".join(names) + ">(").encode(), 1
        )
    trace_expected = dict(expected)
    trace_expected["events"] = [
        dict(
            event, function=nodes[event["function"]].get("template", event["function"])
        )
        for event in expected["events"]
    ]
    with tempfile.TemporaryDirectory(prefix="call-witness-") as directory:
        work = Path(directory)
        probe = work / "probe.spx"
        probe.write_bytes(source)
        first = None
        if (
            not generic
            and not structured
            and all(p["type_id"] != "usize" for p in node["params"])
        ):
            first = regression.evaluate(
                compiler,
                work,
                source,
                {"revision": info["revision"]},
                node,
                item["args"],
            )
            require(
                review.encode(first["outcome"]) == review.encode(expected["outcome"]),
                "interpreter outcome mismatch",
            )
        wire_graph, binary = review.compile_snapshot(compiler, wrapped)
        require(binary == info["compiler"], "compiler changed")
        graph = review.decode(wire_graph)
        scalar_matches = info["schema"] == "semaprax.graph.v16" and not variants
        if scalar_matches:
            require(
                profile is None and graph.get("schema") == "semaprax.graph.v16",
                "invalid scalar match profile",
            )
        wrapped_nodes, _ = call_inventory.inventory(
            graph,
            variants=variants,
            variant_calls=profile is not None,
            allow_bitwise=allow_bitwise,
            scalar_matches=scalar_matches,
        )
        if profile is not None:
            profile.check_layouts(graph)
        require(
            selector in wrapped_nodes
            and all(
                key in wrapped_nodes
                and review.encode(wrapped_nodes[key]) == review.encode(value)
                for key, value in nodes.items()
            ),
            "wrapper changed original functions",
        )
        pending = [wrapped_nodes[selector]["body"]]
        calls = []
        while pending:
            value = pending.pop()
            if type(value) is dict:
                if value.get("kind") == "call":
                    calls.append(value.get("callee"))
                pending.extend(value.values())
            elif type(value) is list:
                pending.extend(value)
        require(calls == [root], "wrapper does not call root")
        probe.write_bytes(wrapped)
        code, wire = regression.run(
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
        require(code == 1 and probe.read_bytes() == wrapped, "trace refused or changed")
        check_trace(
            json.loads(wire), wrapped, graph["revision"], selector, trace_expected
        )
        return dict(
            mode="interpreter_wrapper"
            if generic or structured
            else "interpreter_trace",
            **({"interpreter": first["interpreter"]} if first else {}),
            trace=review.digest(wire),
            wrapper=review.digest(wrapped),
            **evidence,
        )
