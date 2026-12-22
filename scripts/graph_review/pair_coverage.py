"""Independent execution accounting for four-i64 boundary comparisons."""

from itertools import combinations, product

import review
from regression import require


def summarize(row, strength=2):
    """Reconstruct the oracle directly from typed assignments and trial arguments."""
    require(type(strength) is int and strength in (2, 3, 4), "invalid strength")
    if strength > 2:
        require(
            "packing" in row and row.get("parameters") == ["i64"] * 4,
            "expected packed four-i64 receipt",
        )
    trials = row["trials"]
    values = []
    for trial in trials:
        args = trial["arguments"]
        require(
            type(args) is list
            and len(args) == 4
            and all(
                type(v) is str
                and len(v) <= 20
                and str(int(v)) == v
                and -(1 << 63) <= int(v) < 1 << 63
                for v in args
            ),
            "invalid four-i64 sample",
        )
        require(trial["outcome"]["kind"] == "returned", "unsuccessful execution")
        values.append(tuple(map(int, args)))
    require(
        0 < len(values) <= 16 and len(set(values)) == len(values),
        "invalid execution count",
    )
    boundaries = (-(1 << 63), -1, 0, 1, (1 << 63) - 1)
    expected = [
        [[i, v] for i, v in zip(cols, vs, strict=True)]
        for size in range(strength + 1)
        for cols in combinations(range(4), size)
        for vs in product(boundaries, repeat=size)
    ]
    require(
        review.encode([t["target"] for t in row["targets"]]) == review.encode(expected),
        "invalid target inventory",
    )
    hits_by_size = [0] * (strength + 1)
    covered = unreachable = 0
    packed = "packing" in row
    prefix = row["packing"]["accepted"] if packed else 0
    require(
        type(prefix) is int and 0 <= prefix <= len(values), "invalid packing prefix"
    )
    require(
        all(v in boundaries for args in values[:prefix] for v in args),
        "interior packed input",
    )
    queries = 0
    available = prefix
    for target, result in zip(expected, row["targets"], strict=True):
        hits = [
            n for n, args in enumerate(values) if all(args[i] == v for i, v in target)
        ]
        require(
            review.encode(hits) == review.encode(result["covered_by"]), "coverage drift"
        )
        status = result["status"]
        require(
            status in ("sampled", "unreachable", "unknown", "unattempted"),
            "invalid target status",
        )
        reused = packed and any(i < available for i in hits)
        query = not reused and available < 16 and queries < 96
        if packed:
            require(result["queried"] is query, "unexpected solver work")
        if reused:
            require(
                status == "sampled" and result["sample"] == hits[0],
                "packed sample mismatch",
            )
        else:
            require((status != "unattempted") == query, "unexpected target status")
        if status == "sampled":
            index = result["sample"]
            require(
                type(index) is int and index in hits and index <= available,
                "wrong sample",
            )
            available += index == available
        elif status == "unreachable":
            require(not hits, "contradictory coverage")
            unreachable += 1
        queries += query
        if hits:
            covered += 1
            hits_by_size[len(target)] += 1
    require(
        queries <= 96 and available == len(values),
        "query limit or unexplained execution",
    )
    if packed:
        work = row["packing"]
        require(
            type(work["solver_queries"]) is int
            and work["solver_queries"] == queries
            and work["covered"] == covered
            and work["candidates"] == work["tested"] == 625,
            "packing accounting drift",
        )
    return dict(
        executions=len(values),
        covered=covered,
        pair_hits=hits_by_size[2],
        gaps=len(expected) - covered - unreachable,
        unreachable=unreachable,
        solver_queries=queries,
        boundary_checks=625 if packed else 0,
        **({"hits_by_size": hits_by_size} if strength > 2 else {}),
    )
