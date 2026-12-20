"""Per-function inventory evidence; no static or runtime proof is inferred."""


def rows(graph, snapshot):
    result = []
    functions = snapshot.get("functions", {}) if snapshot is not None else {}
    for index, node in enumerate(graph["nodes"]):
        kind = node.get("kind") if type(node) is dict else None
        if kind not in ("function", "function_template", "function_instance"):
            continue
        identity = node.get("id")
        row = {
            "id": identity if type(identity) is str else None,
            "kind": kind,
            "node_index": index,
            "requires": None,
            "ensures": None,
            "coverage": "unknown",
            "reason": "unsupported_graph",
        }
        if kind != "function":
            row["reason"] = "unsupported_callable_kind"
        elif identity in functions:
            known = functions[identity]
            row.update(
                requires=known["requires"],
                ensures=known["ensures"],
                coverage="inventoried",
                reason=None,
            )
        result.append(row)
    counts = {}
    for row in result:
        key = row["coverage"]
        counts[key] = counts.get(key, 0) + 1
    return {
        "status": "complete"
        if all(r["coverage"] == "inventoried" for r in result) and bool(result)
        else "incomplete",
        "counts": counts,
        "total": len(result),
        "rows": result,
    }


def trace(doc, source_digest, revision, root, nodes, expected, code):
    if (
        type(doc) is not dict
        or set(doc)
        != {"schema", "revision", "source", "function", "outcome", "events", "dropped"}
        or doc["schema"] != "semaprax.contract-trace.v1"
        or doc["source"] != source_digest
        or doc["revision"] != revision
        or doc["function"] != root
        or type(doc["dropped"]) is not int
        or doc["dropped"] < 0
        or type(doc["events"]) is not list
        or len(doc["events"]) > 4096
    ):
        raise ValueError("contract trace binding")
    outcome = doc["outcome"]
    if type(outcome) is not dict or outcome.get("kind") != expected["kind"]:
        raise ValueError("contract trace outcome mismatch")
    if outcome["kind"] == "returned":
        if (
            set(outcome) != {"kind", "value"}
            or code != 0
            or expected.get("type") != "i64"
            or type(outcome.get("value")) is not int
            or str(outcome["value"]) != expected.get("value")
        ):
            raise ValueError("contract trace return mismatch")
    elif (
        code != 1
        or outcome != expected
        or (outcome["kind"] == "failed" and type(outcome["status"]["code"]) is not int)
    ):
        raise ValueError("contract trace failure mismatch")
    valid = set()
    for identity, node in nodes.items():
        for phase in ("requires", "ensures"):
            for clause in node[phase + "_graph"]:
                valid.add((identity, phase, clause["id"]))
    for event in doc["events"]:
        if (
            type(event) is not dict
            or set(event) != {"function", "phase", "clause", "outcome"}
            or (event["function"], event["phase"], event["clause"]) not in valid
            or event["outcome"] not in ("passed", "failed", "aborted")
        ):
            raise ValueError("invalid contract trace event")
    if code == 0 and any(event["outcome"] != "passed" for event in doc["events"]):
        raise ValueError("unsuccessful clause in a returned trace")
    return doc
