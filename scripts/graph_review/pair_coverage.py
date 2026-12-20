"""Independent execution accounting for the four-i64 pair comparison."""

from itertools import combinations, product

import review
from regression import require


def summarize(row):
    """Reconstruct the oracle directly from typed assignments and trial arguments."""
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
        for size in range(3)
        for cols in combinations(range(4), size)
        for vs in product(boundaries, repeat=size)
    ]
    require(
        review.encode([t["target"] for t in row["targets"]]) == review.encode(expected),
        "invalid target inventory",
    )
    covered = pair_hits = unreachable = 0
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
            pair_hits += len(target) == 2
    require(
        queries <= 96 and available == len(values),
        "query limit or unexplained execution",
    )
    if packed:
        work = row["packing"]
        require(
            work["solver_queries"] == queries
            and work["covered"] == covered
            and work["candidates"] == work["tested"] == 625,
            "packing accounting drift",
        )
    return dict(
        executions=len(values),
        covered=covered,
        pair_hits=pair_hits,
        gaps=len(expected) - covered - unreachable,
        unreachable=unreachable,
        solver_queries=queries,
        boundary_checks=625 if packed else 0,
    )
