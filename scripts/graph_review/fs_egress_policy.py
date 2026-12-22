"""Evaluate caller-defined budgets over a complete filesystem flow report."""

import re
import review

KEYS = ("source", "sink", "kind", "role", "branch")
ROLES = {"path", "path_length", "payload", "payload_length"}
REPORT_KEYS = {
    "schema",
    "authority",
    "compiler",
    "source",
    "graph",
    "revision",
    "inventory",
    "function",
    "sources",
    "sinks",
    "findings",
    "unselected_sinks",
    "nonclaims",
}
FINDING_KEYS = set(KEYS) | {"source_expression", "sink_expression", "witness"}
NONCLAIMS = [
    "structural_dependencies_in_admitted_fragment",
    "no_noninterference_or_safety_proof",
    "no_grant_or_enforcement",
]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def label(value):
    return (
        type(value) is str
        and bool(value)
        and len(value.encode("utf-8")) <= 256
        and "*" not in value
    )


def route(row, sources, sinks):
    require(row["source"] in sources and row["sink"] in sinks, "unknown label")
    kind, role, branch = row["kind"], row["role"], row["branch"]
    require(
        (
            kind in ("data", "control_value")
            and type(role) is str
            and role in ROLES
            and branch is None
        )
        or (
            kind == "control_site"
            and role == "execution"
            and branch in ("then", "else", "rhs_true", "rhs_false")
        ),
        "invalid route",
    )
    return tuple(row[k] for k in KEYS)


def ordering(key):
    return key[:-1] + (key[-1] or "",)


def evaluate(report, policy_raw):
    require(
        type(report) is dict
        and set(report) == REPORT_KEYS
        and report["schema"] == "semaprax.fs-flow.v1"
        and report["authority"] == "none",
        "invalid flow report",
    )
    require(
        type(report["function"]) is str and bool(report["function"]), "invalid function"
    )
    for name in ("compiler", "source", "graph", "revision", "inventory"):
        require(
            type(report[name]) is str
            and re.fullmatch(r"sha256:[0-9a-f]{64}", report[name]) is not None,
            "invalid report digest",
        )
    require(
        type(report["unselected_sinks"]) is int
        and report["unselected_sinks"] == 0
        and report["nonclaims"] == NONCLAIMS,
        "incomplete report",
    )
    for name in ("sources", "sinks"):
        entries = report[name]
        require(
            type(entries) is dict
            and len(entries) <= 64
            and all(
                label(k) and type(v) is str and bool(v) and len(v.encode()) <= 4096
                for k, v in entries.items()
            )
            and len(set(entries.values())) == len(entries),
            "invalid selection",
        )
    require(bool(report["sources"]), "no sources")
    require(
        type(report["findings"]) is list and len(report["findings"]) <= 4096,
        "invalid findings",
    )
    counts, first = {}, {}
    for index, finding in enumerate(report["findings"]):
        require(
            type(finding) is dict
            and set(finding)
            in (FINDING_KEYS, FINDING_KEYS | {"source_calls", "sink_calls"}),
            "invalid finding",
        )
        require(label(finding["source"]) and label(finding["sink"]), "invalid label")
        require(
            all(
                type(finding[k]) is list
                and all(type(x) is str and x for x in finding[k])
                for k in ("source_calls", "sink_calls")
                if k in finding
            ),
            "invalid call path",
        )
        key = route(finding, report["sources"], report["sinks"])
        require(
            finding["source_expression"] == report["sources"][key[0]]
            and finding["sink_expression"] == report["sinks"][key[1]]
            and type(finding["witness"]) is list
            and bool(finding["witness"])
            and all(type(x) is str and x for x in finding["witness"]),
            "invalid witness",
        )
        counts[key] = counts.get(key, 0) + 1
        first.setdefault(key, index)
    require(
        type(policy_raw) is bytes and len(policy_raw) <= 1048576, "invalid policy bytes"
    )
    policy = review.decode(policy_raw, 1048576)
    require(
        type(policy) is dict
        and set(policy) == {"schema", "function", "rules"}
        and policy["schema"] == "semaprax.fs-egress-policy.v1"
        and policy["function"] == report["function"]
        and type(policy["rules"]) is list
        and len(policy["rules"]) <= 4096,
        "invalid policy",
    )
    limits = {}
    for rule in policy["rules"]:
        require(
            type(rule) is dict
            and set(rule) == set(KEYS) | {"max_witnesses"}
            and label(rule["source"])
            and label(rule["sink"]),
            "invalid rule",
        )
        key = route(rule, report["sources"], report["sinks"])
        limit = rule["max_witnesses"]
        require(
            type(limit) is int and 1 <= limit <= 4096 and key not in limits,
            "invalid or duplicate rule",
        )
        limits[key] = limit
    rows = []
    for key in sorted(counts.keys() | limits.keys(), key=ordering):
        count, limit = counts.get(key, 0), limits.get(key, 0)
        rows.append(
            dict(
                zip(KEYS, key),
                limit=limit,
                count=count,
                excess=max(0, count - limit),
                first=first.get(key),
            )
        )
    return dict(
        function=report["function"],
        sources=sorted(report["sources"]),
        sinks=sorted(report["sinks"]),
        decision="deny" if any(r["excess"] for r in rows) else "no_violation",
        routes=rows,
        unused_rules=[
            dict(zip(KEYS, k))
            for k in sorted(limits.keys() - counts.keys(), key=ordering)
        ],
    )


def compare(before, after):
    require(
        all(before[k] == after[k] for k in ("function", "sources", "sinks")),
        "selection labels differ",
    )
    left = {tuple(r[k] for k in KEYS): r for r in before["routes"]}
    right = {tuple(r[k] for k in KEYS): r for r in after["routes"]}
    result = []
    for key in sorted(left.keys() | right.keys(), key=ordering):
        a, b = left.get(key, {}), right.get(key, {})
        ac, bc = a.get("count", 0), b.get("count", 0)
        al, bl = a.get("limit", 0), b.get("limit", 0)
        ae, be = a.get("excess", 0), b.get("excess", 0)
        changes = []
        if not ac and bc:
            changes.append("added")
        if ac and not bc:
            changes.append("removed")
        if bc != ac:
            changes.append("count_increased" if bc > ac else "count_decreased")
        if bl != al:
            changes.append("widened" if bl > al else "tightened")
        if be != ae:
            changes.append(
                "new_excess"
                if not ae
                else "resolved_excess"
                if not be
                else "excess_increased"
                if be > ae
                else "excess_decreased"
            )
        if changes:
            result.append(
                dict(
                    zip(KEYS, key),
                    before_count=ac,
                    after_count=bc,
                    before_limit=al,
                    after_limit=bl,
                    before_excess=ae,
                    after_excess=be,
                    changes=changes,
                )
            )
    return result
