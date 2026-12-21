"""Deterministic projections shared by interpreter and compiled backend audits."""

from itertools import combinations, product

from check import require


def _key(points):
    return tuple(part for point in points for part in point)


def interactions(row, strength=2):
    return {
        _key(points)
        for size in range(1, min(len(row), strength) + 1)
        for points in combinations(enumerate(row), size)
    }


def plan(axes, limit, midpoints=False, strength=2):
    import heapq

    require(1 <= limit <= 256 and 1 <= len(axes) <= 8, "invalid budget or arity")
    require(type(strength) is int and 2 <= strength <= 4, "invalid strength")
    values = []
    for axis in axes:
        n = axis.size
        if not n:
            return [], set()
        ranks = {0, min(1, n - 1), max(0, n - 2), n - 1}
        if midpoints:
            ranks.add((n - 1) // 2)
        values.append([axis.at(i) for i in sorted(ranks)])
    # Generate only the requested projections. Eight five-point axes have
    # 51,490 obligations through strength four, versus 390,625 full rows.
    obligations = {
        _key(zip(indices, selected, strict=True))
        for size in range(1, min(strength, len(values)) + 1)
        for indices in combinations(range(len(values)), size)
        for selected in product(*(values[i] for i in indices))
    }
    remaining = set(obligations)
    chosen = []

    def priority(index, value):
        axis = values[index]
        # Once the high end has been seen, the other extreme wins
        # over a neighboring rank. The median comes before neighbors.
        extreme = value in (axis[0], axis[-1])
        middle = midpoints and len(axis) % 2 == 1 and value == axis[len(axis) // 2]
        return (int(extreme) * 2 + int(middle), value)

    def seed_score(item):
        points = tuple(zip(item[::2], item[1::2], strict=True))
        return (
            sum(point in remaining for point in points),
            len(points),
            tuple(priority(i, v) for i, v in points),
            item,
        )

    class Seed:
        def __init__(self, item):
            self.item = item
            self.score = seed_score(item)

        def __lt__(self, other):
            return self.score > other.score

    # Scores only decrease as singles are covered. Stale scores are upper
    # bounds, so refresh only heap leaders rather than every remaining seed.
    seeds = [Seed(item) for item in remaining]
    heapq.heapify(seeds)
    while remaining and len(chosen) < limit:
        # Seed the row with an unobserved interaction. Avoid spending
        # a small budget repeating one axis while others vary.
        while True:
            top = heapq.heappop(seeds)
            if top.item not in remaining:
                continue
            current = seed_score(top.item)
            if current != top.score:
                top.score = current
                heapq.heappush(seeds, top)
                continue
            seed = top.item
            break
        assignment = dict(zip(seed[::2], seed[1::2], strict=True))
        for i, axis in enumerate(values):
            if i in assignment:
                continue

            def score(v):
                # Count only obligations completed by this new point. All
                # assigned-only projections have identical cost for each v.
                hits = sum(
                    _key(sorted((*others, (i, v)))) in remaining
                    for n in range(1, strength)
                    for others in combinations(assignment.items(), n)
                )
                return (i, v) in remaining, hits, priority(i, v)

            assignment[i] = max(axis, key=score)
        row = tuple(assignment[i] for i in range(len(values)))
        remaining.difference_update(interactions(row, strength))
        chosen.append(row)
    return chosen, obligations
