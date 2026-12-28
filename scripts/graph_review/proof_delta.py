"""Read-only comparison of already authenticated full proof reports.

This module does not authenticate inputs, prove equivalence, or authorize edits.
"""

import json


SCHEMAS = {
    "body": ("semaprax.body-proof.v1", "rows"),
    "calls": ("semaprax.call-proof.v1", "functions"),
    "induction": ("semaprax.induction.v1", "functions"),
    "templates": ("semaprax.template-proof.v1", "templates"),
}
STATES = {"proved", "refuted", "incomplete", "blocked", "conditional"}
EXPRESSION_KINDS = {
    "bool",
    "int",
    "place",
    "binary",
    "unary",
    "if",
    "block",
    "call",
    "call_instance",
    "float",
    "string",
}


def _require(condition, message):
    if not condition:
        raise ValueError(message)


def _encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True)


def _shape(value, bindings):
    """Drop expression identities and positions, preserving semantic references."""
    if isinstance(value, list):
        return [_shape(x, bindings) for x in value]
    if isinstance(value, dict):
        result = {}
        for key, child in value.items():
            if key in {"span", "source_span", "location"} or (
                key == "id" and value.get("kind") in EXPRESSION_KINDS
            ):
                continue
            if key == "root" and isinstance(child, str):
                child = bindings.get(child, child)
            result[key] = _shape(child, bindings)
        return result
    return value


def _bindings(node):
    result = {}
    for i, param in enumerate(node.get("params", [])):
        identity = param.get("id")
        if identity:
            _require(identity not in result, "duplicate parameter binding")
            result[identity] = f"$arg:{i}"
    identity = node.get("result_id")
    if identity:
        _require(identity not in result, "duplicate result binding")
        result[identity] = "$result"
    return result


def _calls(value, charge=None, depth=0):
    if charge is not None:
        charge(depth)
    if isinstance(value, dict):
        if value.get("kind") in ("call", "call_instance"):
            yield value
        for child in value.values():
            yield from _calls(child, charge, depth + 1)
    elif isinstance(value, list):
        for child in value:
            yield from _calls(child, charge, depth + 1)


def _induction_sites(nodes, rows):
    """Check induction.inventory and plan order without loading the solver."""
    _require(
        all(
            node.get("kind") not in ("function_template", "function_instance")
            for node in nodes.values()
        ),
        "ordinary scalar module required",
    )
    functions = {k: v for k, v in nodes.items() if v.get("kind") == "function"}
    _require(0 < len(functions) <= 32, "callable count")
    _require(
        len(rows) == len(functions)
        and all(isinstance(row, dict) for row in rows)
        and [row.get("id") for row in rows] == sorted(functions),
        "induction owner order",
    )
    visits = 0

    def charge(depth):
        nonlocal visits
        visits += 1
        _require(visits <= 200000 and depth <= 100, "graph limit")

    # As in call_inventory, traverse only callable bodies and contracts.
    # Preserve dictionary insertion order, including calls inside arguments.
    budget = 0
    reach = {owner: {owner} for owner in functions}
    sites = {}
    seen = set()
    for owner in sorted(functions):
        node = functions[owner]
        _require(owner and isinstance(node.get("body"), dict), "invalid function")
        budget += 2
        for key in ("requires_graph", "ensures_graph"):
            clauses = node.get(key)
            _require(isinstance(clauses, list), "missing clause inventory")
            budget += len(clauses)
            _require(budget <= 128, "obligation limit")
            _require(next(_calls(clauses, charge), None) is None, "calls in contracts")
        sites[owner] = {}
        for call in _calls(node["body"], charge):
            budget += 1
            _require(budget <= 128, "obligation limit")
            site, target = call.get("id"), call.get("callee")
            _require(
                call["kind"] == "call"
                and type(site) is str
                and site
                and site not in seen
                and type(target) is str
                and target in functions,
                "invalid call identity",
            )
            seen.add(site)
            sites[owner][site] = call
            reach[owner].add(target)

    for via in sorted(functions):
        for group in reach.values():
            if via in group:
                group.update(reach[via])
    for row in rows:
        owner = row["id"]
        node = functions[owner]
        component = sorted(k for k in reach[owner] if owner in reach[k])
        if "component" in row:
            _require(row["component"] == component, "invalid induction component")
        # Match the complete slot sequence from induction.plan. Edges
        # share one ordinal space immediately after the body.
        expected = [("requires", i) for i in range(len(node["requires_graph"]))]
        expected.extend([("domain", 0), ("body", 0)])
        start = len(expected)
        for i, call in enumerate(sites[owner].values()):
            phase = "decrease" if call["callee"] in component else "dependency"
            expected.append((phase, i))
        expected.extend(("ensures", i) for i in range(len(node["ensures_graph"])))
        obligations = row.get("obligations")
        _require(
            isinstance(obligations, list)
            and len(obligations) == len(expected)
            and all(isinstance(ob, dict) for ob in obligations)
            and [(ob.get("phase"), ob.get("index")) for ob in obligations] == expected,
            "induction obligation order",
        )
        for i, (site, call) in enumerate(sites[owner].items()):
            ob = obligations[start + i]
            _require(
                ob.get("clause") == site and ob.get("target") == call["callee"],
                "induction edge mismatch",
            )
    return sites


def _inventory(profile, report, graph):
    schema, field = SCHEMAS[profile]
    _require(
        isinstance(report, dict) and report.get("schema") == schema,
        "expected full report",
    )
    _require(
        isinstance(graph, dict) and isinstance(graph.get("nodes"), list),
        "invalid graph",
    )
    _require(isinstance(report.get(field), list), "missing report rows")
    if profile == "induction":
        _require(len(graph["nodes"]) <= 10000, "invalid node inventory")
    nodes = {}
    for node in graph["nodes"]:
        _require(
            isinstance(node, dict) and isinstance(node.get("id"), str), "invalid node"
        )
        _require(node["id"] not in nodes, "duplicate node")
        nodes[node["id"]] = node
    induction = _induction_sites(nodes, report[field]) if profile == "induction" else None
    result = {}
    owners = set()
    reported_ids = set()
    for row in report[field]:
        _require(
            isinstance(row, dict) and row.get("id") in nodes, "unknown proof owner"
        )
        _require(row["id"] not in reported_ids, "duplicate proof owner")
        reported_ids.add(row["id"])
        node = nodes[row["id"]]
        if node.get("kind") == "function_instance":
            _require(
                isinstance(node.get("template"), str)
                and isinstance(node.get("type_arguments"), list),
                "invalid instance owner",
            )
            owner = ("instance", node["template"], _encode(node["type_arguments"]))
        else:
            _require(
                node.get("kind") in {"function", "function_template"}
                and node.get("persistent") is True,
                "nonpersistent owner",
            )
            owner = ("declaration", row["id"])
        _require(owner not in owners, "duplicate owner")
        owners.add(owner)
        obligations = row.get("obligations")
        _require(isinstance(obligations, list), "missing obligations")
        if profile == "templates" and row.get("reason") == "unsupported_template":
            raise ValueError("unsupported template has no obligation inventory")
        bindings = _bindings(node)
        sites = (
            induction[row["id"]]
            if induction is not None
            else {x.get("id"): x for x in _calls(node.get("body")) if x.get("id")}
        )
        seen = set()
        for ob in obligations:
            _require(isinstance(ob, dict), "invalid obligation")
            phase, index, state = ob.get("phase"), ob.get("index"), ob.get("status")
            _require(
                phase
                in {"requires", "ensures", "body", "domain", "decrease", "dependency"}
                and type(index) is int
                and index >= 0
                and state in STATES,
                "invalid obligation",
            )
            _require((phase, index) not in seen, "duplicate obligation")
            seen.add((phase, index))
            if phase in {"requires", "ensures"}:
                clauses = node.get(phase + "_graph")
                _require(
                    isinstance(clauses, list) and index < len(clauses), "missing clause"
                )
                shape = _encode(_shape(clauses[index], bindings))
            elif phase in {"decrease", "dependency"}:
                site = sites.get(ob.get("clause"))
                _require(site is not None, "missing call site")
                shape = _encode(_shape(site, bindings))
            else:
                _require(index == 0, "invalid structural obligation")
                shape = "structural"
            key = (owner, phase, shape)
            result.setdefault(key, []).append((index, ob, row))
        phases = ("ensures",) if profile == "templates" else ("requires", "ensures")
        for phase in phases:
            clauses = node.get(phase + "_graph")
            _require(isinstance(clauses, list), "missing clause inventory")
            _require(
                {i for p, i in seen if p == phase} == set(range(len(clauses))),
                "partial clause inventory",
            )
        if profile != "templates":
            _require(
                {("domain", 0), ("body", 0)} <= seen, "partial structural inventory"
            )
    expected_kinds = (
        {"function_template"}
        if profile == "templates"
        else {"function", "function_instance"}
        if profile == "calls"
        else {"function"}
    )
    expected = {
        key for key, node in nodes.items() if node.get("kind") in expected_kinds
    }
    _require(reported_ids == expected, "partial owner inventory")
    return result


def _detail(profile, entry):
    index, ob, row = entry
    result = {"index": index, "status": ob["status"]}
    for name in ("reason", "args", "countermodel", "replay", "core", "target"):
        if name in ob:
            result[name] = ob[name]
    # Induction replays belong to the function. Its failing frame may even
    # be in a different function. Keep that evidence in the full receipt.
    if profile != "induction" and "replay" not in result and "replay" in row:
        result["replay"] = row["replay"]
    return result


def compare(profile, before_report, before_graph, after_report, after_graph):
    _require(profile in SCHEMAS, "unknown proof profile")
    before = _inventory(profile, before_report, before_graph)
    after = _inventory(profile, after_report, after_graph)
    counts = dict(
        lost=0, removed=0, added=0, recovered=0, changed=0, moved=0, unchanged=0
    )
    changes = []
    for key in sorted(before.keys() | after.keys()):
        old, new = before.get(key, []), after.get(key, [])
        # Identical duplicate shapes at different indices cannot be matched safely.
        if len(old) > 1 or len(new) > 1:
            _require(
                [x[0] for x in old] == [x[0] for x in new],
                "ambiguous duplicate obligations",
            )
        pairs = [
            (old[i] if i < len(old) else None, new[i] if i < len(new) else None)
            for i in range(max(len(old), len(new)))
        ]
        for left, right in pairs:
            a = _detail(profile, left) if left else None
            b = _detail(profile, right) if right else None
            if a is None:
                kind = "added"
            elif b is None:
                kind = "removed"
            elif a["status"] == "proved" and b["status"] != "proved":
                kind = "lost"
            elif a["status"] != "proved" and b["status"] == "proved":
                kind = "recovered"
            elif a["index"] != b["index"]:
                kind = "moved"
            elif a != b:
                kind = "changed"
            else:
                kind = "unchanged"
            counts[kind] += 1
            if kind != "unchanged":
                changes.append(
                    dict(kind=kind, owner=list(key[0]), phase=key[1], before=a, after=b)
                )
    return dict(
        schema="semaprax.proof-delta.v1",
        authority="none",
        profile=profile,
        counts=counts,
        changes=changes,
    )
