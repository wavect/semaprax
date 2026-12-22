"""Evaluate alternate returns across two checked contracts on a common schedule."""

from collections import Counter
from itertools import zip_longest

import result_predicates

LIMIT = 4096
ORDER = (
    "new_permission",
    "inconclusive",
    "restricted",
    "shared_permission",
    "both_reject",
)


def repair(original, function, args, before, after):
    """Check a would-be repair against the previous invocation's obligations."""
    value = after["evidence"]["outcome"]["value"]
    if (
        before["kind"] == "runtime"
        or before["evidence"]["site"]["function"] != function
        or before["evidence"]["site"]["arguments"] != before["evidence"]["arguments"]
    ):
        # A guard can call this same function with different arguments and
        # fail its postcondition before the outer invocation is admitted.
        admission = result_predicates.admit(original, function, args)
        if admission["status"] != "accepted":
            return "unverified_repair", dict(phase="requires", **admission)
    checked = result_predicates.assess(original, function, args, value)
    verdict = {
        "accepted": "repaired",
        "rejected": "original_violation",
        "inconclusive": "unverified_repair",
    }[checked["status"]]
    return verdict, dict(phase="ensures", **checked)


def candidates(signature, args, old, new):
    # When actuals differ each is an alternate for the other revision.
    pool = dict.fromkeys((old, new)) if old != new else {}
    if signature["result"] == "bool":
        pool["false" if old == "true" else "true"] = None
    else:
        low, high = -(1 << 63), (1 << 63) - 1
        for anchor in dict.fromkeys((old, new)):
            for neighbor in (int(anchor) - 1, int(anchor) + 1):
                if low <= neighbor <= high:
                    pool[str(neighbor)] = None
        for (_, kind), arg in zip(signature["parameters"], args, strict=True):
            if kind == "i64":
                pool[arg] = None
        for value in (0, -1, 1, low, high):
            pool[str(value)] = None
    if old == new:
        pool.pop(old, None)
    return list(pool)


def classify(old, new):
    if "inconclusive" in (old, new):
        return "inconclusive"
    return {
        ("rejected", "accepted"): "new_permission",
        ("accepted", "rejected"): "restricted",
        ("accepted", "accepted"): "shared_permission",
        ("rejected", "rejected"): "both_reject",
    }[(old, new)]


def compare(rows, signature, function, old_nodes, new_nodes, limit):
    if type(limit) is not int or not 1 <= limit <= LIMIT:
        raise ValueError("invalid result challenge budget")
    pools = []
    for index, row in enumerate(rows):
        if row["change"] not in ("same_return", "changed_result", "repaired"):
            continue
        after = row["after"]["evidence"]["outcome"]["value"]
        # A verified repair has one observed value satisfying both contracts.
        before = (
            after
            if row["change"] == "repaired"
            else row["before"]["evidence"]["outcome"]["value"]
        )
        values = candidates(signature, row["arguments"], before, after)
        pools.append([(index, value) for value in values])
    eligible = sum(map(len, pools))
    trials = []
    counts = Counter()
    for round_ in zip_longest(*pools):
        for item in round_:
            if len(trials) == limit:
                break
            if item is None:
                continue
            index, value = item
            row = rows[index]
            checks = {}
            for side, nodes in (("before", old_nodes), ("after", new_nodes)):
                checked = result_predicates.assess(
                    nodes, function, row["arguments"], value
                )
                if (
                    row[side]["kind"] == "returned"
                    and value == row[side]["evidence"]["outcome"]["value"]
                    and checked["status"] == "rejected"
                ):
                    raise ValueError("result evaluation disagrees with checked return")
                checks[side] = checked
            change = classify(checks["before"]["status"], checks["after"]["status"])
            trials.append(dict(row=index, value=value, change=change, **checks))
            counts[change] += 1
        if len(trials) == limit:
            break
    return dict(
        limit=limit,
        type=signature["result"],
        shared_calls=len(pools),
        eligible=eligible,
        attempted=len(trials),
        skipped=eligible - len(trials),
        counts={key: counts[key] for key in ORDER},
        trials=trials,
    )


def decision(ordinary, result):
    if ordinary not in ("repaired", "preserved", "incomplete"):
        return ordinary
    if result["counts"]["new_permission"]:
        return "weakened"
    if result["counts"]["inconclusive"] or result["skipped"] or not result["attempted"]:
        return "incomplete"
    return ordinary
