"""Bind checked Web changes to scalar result places by field identity."""

from copy import deepcopy
import json
import re

import call_eval
import call_inventory
import prove_body
import prove_calls
from regression import require


def _action_result(node, declarations):
    # The Web compiler has already bound the action and ruled out invariants
    # on Changes. Check the stored field and initializer types independently.
    body = node["body"]
    result = node["return_type_id"]
    while body["kind"] == "block":
        require(
            body["statements"] == []
            and body["type_id"] == result
            and body["ownership_mode"] == "value",
            "expected direct action",
        )
        body = body["tail"]
    require(
        body["kind"] == "construct_record"
        and body["type_id"] == result
        and body["ownership_mode"] == "value"
        and 1 <= len(body["fields"]) <= 8,
        "expected one to eight result fields",
    )
    record = declarations[body["record"]]
    entries = {e["field"]: e["value"] for e in body["fields"]}
    require(
        record["kind"] == "record"
        and record["type_id"] == result
        and len(entries) == len(body["fields"]) == len(record["fields"])
        and entries.keys() == set(record["fields"])
        and record["name"].endswith("Changes")
        and record["id"] + "#invariant" not in declarations,
        "invalid changes record",
    )
    owner = record["name"].removesuffix("Changes")
    stored = [
        n for n in declarations.values() if n["kind"] == "record" and n["name"] == owner
    ]
    require(len(stored) == 1 and owner.isascii() and owner, "missing action owner")
    path = re.sub(r"(?<!^)([A-Z])", r"_\1", owner).lower()
    require(
        re.fullmatch(
            re.escape(path) + r"_action_[a-z][a-z0-9]*(?:_[a-z][a-z0-9]*)*",
            node["name"],
        ),
        "invalid action name",
    )
    fields = {}
    for i, key in enumerate(record["fields"]):
        field, value = declarations[key], entries[key]
        kind, name = field["type_id"], field["name"]
        require(
            field["kind"] == "field"
            and field["owner"] == record["id"]
            and field["index"] == i
            and kind in ("i64", "bool")
            and value["type_id"] == kind
            and value["ownership_mode"] == "value"
            and name not in {f["name"] for f in fields.values()}
            and sum(
                declarations[k]["name"] == name and declarations[k]["type_id"] == kind
                for k in stored[0]["fields"]
            )
            == 1,
            "invalid action field",
        )
        fields[key] = dict(id=key, name=name, type_id=kind, ownership_mode="value")
    require(
        node["result"]
        == dict(id=node["result_id"], type_id=result, ownership_mode="value"),
        "invalid result identity",
    )

    # Project only the root result. A multi-field record keeps the
    # original ordered constructor. Its fields become separate bindings
    # in the postconditions only after every initializer has succeeded.
    pending = list(node["ensures_graph"])
    while pending:
        expr = pending.pop()
        if type(expr) is list:
            pending.extend(expr)
        elif type(expr) is dict:
            if (
                expr.get("kind") == "place"
                and expr["place"]["root"] == node["result_id"]
            ):
                projections = expr["place"]["projections"]
                require(len(projections) == 1, "expected direct result field")
                key = projections[0]["field"]
                require(
                    projections == [dict(kind="field", field=key)]
                    and key in fields
                    and expr["type_id"] == fields[key]["type_id"]
                    and expr["ownership_mode"] == "value",
                    "wrong action result projection",
                )
                expr["place"] = dict(
                    root=key if len(fields) > 1 else node["result_id"], projections=[]
                )
            pending.extend(expr.values())
    if len(fields) == 1:
        key, value = next(iter(entries.items()))
        node["body"] = value
        node["return_type_id"] = node["result"]["type_id"] = value["type_id"]
        return key
    node["body"] = body
    return fields


def _declarations(graph):
    require(
        graph["schema"] == "semaprax.webapp.graph.v1"
        and graph["node_schema"] == "semaprax.graph.v10"
        and graph["view"] == {"kind": "library"}
        and graph["permits"] == []
        and 0 < len(graph["nodes"]) <= 10000,
        "expected a pure Web library",
    )
    declarations = {}
    for node in graph["nodes"]:
        key = node["id"]
        require(
            type(key) is str
            and key
            and key not in declarations
            and key not in call_eval.BITWISE,
            "duplicate or reserved declaration",
        )
        declarations[key] = node
    return declarations


def _candidates(declarations):
    records = {}
    for node in declarations.values():
        if node["kind"] == "record":
            key = node["type_id"]
            require(key not in records, "ambiguous action result record")
            records[key] = node
    actions = [
        n
        for n in declarations.values()
        if n["kind"] == "function"
        and "_action_" in n["name"]
        and n["return_type_id"] in records
    ]
    require(actions, "no record-returning Web actions found")
    return actions, records


def listing(graph, limit):
    declarations = _declarations(graph)
    candidates, records = _candidates(declarations)
    output = bytearray()

    def label(name):
        return (
            name if re.fullmatch(r"[a-zA-Z_][a-zA-Z_0-9]*", name) else json.dumps(name)
        )

    for node in candidates:
        record = records[node["return_type_id"]]
        params = ", ".join(label(p["name"]) for p in node["params"])
        fields = ", ".join(label(declarations[k]["name"]) for k in record["fields"])
        identity = (
            "id " + json.dumps(node["id"])
            if node.get("persistent") is True
            and node.get("identity_origin") == "explicit"
            else "add @id"
        )
        output.extend(
            f"{label(node['name'])}({params}) -> {{{fields}}}  {identity}\n".encode()
        )
        require(len(output) <= limit, "response limit")
    return bytes(output)


def project(graph, roots):
    declarations = _declarations(graph)
    if roots is None:
        # Enumerate before applying proof restrictions.
        candidates, _ = _candidates(declarations)
        roots = [n["id"] for n in candidates]
    require(
        0 < len(roots) <= prove_body.MAX_FUNCTIONS and len(set(roots)) == len(roots),
        "select distinct actions",
    )
    require(
        all(root in declarations for root in roots),
        "unknown action. Use --list-actions to inspect available actions",
    )
    fields, selected, pending = {}, {}, list(roots)
    while pending:
        key = pending.pop()
        if key in selected:
            continue
        require(
            len(selected) < prove_body.MAX_FUNCTIONS and key in declarations,
            "unknown or excessive dependencies",
        )
        node = deepcopy(declarations[key])
        require(
            node["kind"] == "function"
            and node["effects"] == []
            and node["cleanup"]["slots"] == []
            and node["cleanup"]["entry_state"]["live_owned_parameters"] == [],
            "expected pure value function",
        )
        require(
            node.get("persistent") is True
            and node.get("identity_origin") == "explicit",
            f"add an explicit @id to {node['name']!r} before checking this action",
        )
        if key in roots:
            try:
                fields[key] = _action_result(node, declarations)
            except ValueError as exc:
                raise ValueError(
                    f"{node['name']!r} needs a direct Changes result ({exc})"
                ) from exc
        require(
            (key in roots or node["return_type_id"] in ("bool", "i64"))
            and all(
                p["type_id"] in ("bool", "i64") and p["ownership_mode"] == "value"
                for p in node["params"]
            ),
            "non-scalar dependency",
        )
        calls = set(
            prove_calls.dependencies(
                [node["requires_graph"], node["body"], node["ensures_graph"]]
            )
        )
        require(
            calls == set(node["calls"]) and not calls.intersection(roots),
            "unexpected action dependency",
        )
        selected[key] = node
        pending.extend(sorted(calls - call_eval.BITWISE))
    require(
        sum(
            2 + len(n["requires_graph"]) + len(n["ensures_graph"])
            for n in selected.values()
        )
        <= prove_body.MAX_OBLIGATIONS,
        "too many obligations",
    )
    # This is a private input to the scalar signature validator. Evidence
    # always names the original unmodified Web graph and compiler instead.
    scalar = dict(
        schema=graph["node_schema"],
        view=dict(kind="module"),
        nodes=list(selected.values()),
    )
    nodes, templates = call_inventory.inventory(scalar, allow_bitwise=True)
    require(not templates, "generic actions unsupported")
    return nodes, fields
