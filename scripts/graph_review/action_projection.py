"""Reduce one checked, invariant-free Changes field to its scalar initializer."""

from copy import deepcopy
import re

import call_eval
import call_inventory
import prove_body
import prove_calls
from regression import require


def _scalar_result(node, declarations):
    # The Web compiler has already bound the action and ruled out invariants
    # on Changes. Restrict this proof further to one matching stored field.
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
        and len(body["fields"]) == 1,
        "expected one result field",
    )
    record = declarations[body["record"]]
    entry = body["fields"][0]
    field = declarations[entry["field"]]
    kind = field["type_id"]
    require(
        record["kind"] == "record"
        and record["type_id"] == result
        and record["fields"] == [field["id"]]
        and record["name"].endswith("Changes")
        and field["kind"] == "field"
        and field["owner"] == record["id"]
        and field["index"] == 0
        and kind in ("i64", "bool")
        and entry["value"]["type_id"] == kind
        and entry["value"]["ownership_mode"] == "value"
        and record["id"] + "#invariant" not in declarations,
        "invalid singleton changes record",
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
        )
        and sum(
            declarations[key]["name"] == field["name"]
            and declarations[key]["type_id"] == kind
            for key in stored[0]["fields"]
        )
        == 1,
        "invalid action name or field",
    )
    require(
        node["result"]
        == dict(id=node["result_id"], type_id=result, ownership_mode="value"),
        "invalid result identity",
    )

    # A single scalar initializer has no sibling evaluations to erase.
    # Rewrite exactly its result place, never an input or a helper's result.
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
                require(
                    expr["place"]["projections"]
                    == [dict(kind="field", field=field["id"])]
                    and expr["type_id"] == kind
                    and expr["ownership_mode"] == "value",
                    "wrong action result projection",
                )
                expr["place"]["projections"] = []
            pending.extend(expr.values())
    node["body"] = entry["value"]
    node["return_type_id"] = node["result"]["type_id"] = kind
    return field["id"]


def project(graph, roots):
    require(
        graph["schema"] == "semaprax.webapp.graph.v1"
        and graph["node_schema"] == "semaprax.graph.v10"
        and graph["view"] == {"kind": "library"}
        and graph["permits"] == []
        and 0 < len(graph["nodes"]) <= 10000,
        "expected a pure Web library",
    )
    if roots is None:
        # Enumerate before applying proof restrictions. In particular a
        # multi-field action must block this request, not disappear from it.
        record_types = {n["type_id"] for n in graph["nodes"] if n["kind"] == "record"}
        roots = [
            n["id"]
            for n in graph["nodes"]
            if n["kind"] == "function"
            and "_action_" in n["name"]
            and n["return_type_id"] in record_types
        ]
        require(roots, "no record-returning Web actions found")
    require(
        0 < len(roots) <= prove_body.MAX_FUNCTIONS and len(set(roots)) == len(roots),
        "select distinct actions",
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
                fields[key] = _scalar_result(node, declarations)
            except ValueError as exc:
                raise ValueError(
                    f"{node['name']!r} needs a direct single-field Changes result ({exc})"
                ) from exc
        require(
            node["return_type_id"] in ("bool", "i64")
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
