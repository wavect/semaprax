"""Differential checks for deterministic boundary and cover planners."""

import random
import unittest

import pairs
import suite


class Axis:
    def __init__(self, values):
        self.values = values
        self.size = len(values)

    def at(self, index):
        return self.values[index]


def reference_plan(axes, limit, midpoints):
    values = []
    for axis in axes:
        n = axis.size
        if not n:
            return [], set()
        ranks = {0, min(1, n - 1), max(0, n - 2), n - 1}
        if midpoints:
            ranks.add((n - 1) // 2)
        values.append([axis.at(i) for i in sorted(ranks)])
    singles = {(i, x) for i, axis in enumerate(values) for x in axis}
    obligations = singles | {
        (i, x, j, y) for i, x in singles for j, y in singles if i < j
    }
    remaining = set(obligations)
    chosen = []

    def priority(index, value):
        axis = values[index]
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

    while remaining and len(chosen) < limit:
        seed = max(remaining, key=seed_score)
        assignment = dict(zip(seed[::2], seed[1::2], strict=True))
        for i, axis in enumerate(values):
            if i in assignment:
                continue

            def score(v):
                hits = sum(
                    (i, v, j, y) in remaining if i < j else (j, y, i, v) in remaining
                    for j, y in assignment.items()
                )
                return (i, v) in remaining, hits, priority(i, v)

            assignment[i] = max(axis, key=score)
        row = tuple(assignment[i] for i in range(len(values)))
        remaining -= pairs.interactions(row)
        chosen.append(row)
    return chosen, obligations


def reference_cover(masks, threshold):
    def include(layers, mask):
        return (layers[0] | mask,) + tuple(
            current | (previous & mask) for previous, current in zip(layers, layers[1:])
        )

    empty = (0,) * threshold
    ids = sorted(key for key, mask in masks.items() if mask)
    target = empty
    for key in ids:
        target = include(target, masks[key])
    best = tuple(ids)

    def visit(start, chosen, layers):
        nonlocal best
        if layers == target:
            best = min(best, chosen, key=lambda selection: (len(selection), selection))
            return
        if len(chosen) >= len(best):
            return
        for i in range(start, len(ids)):
            updated = include(layers, masks[ids[i]])
            if updated != layers:
                visit(i + 1, chosen + (ids[i],), updated)

    visit(0, (), empty)
    return list(best)


class PlannerTests(unittest.TestCase):
    def test_boundary_differential_and_prefixes(self):
        randomizer = random.Random(2465)
        examples = [[Axis([])], [Axis([0])], [Axis([0, 1]) for _ in range(8)]]
        examples += [
            [
                Axis(
                    sorted(
                        randomizer.sample(range(-15, 16), randomizer.randrange(1, 8))
                    )
                )
                for _ in range(randomizer.randrange(1, 6))
            ]
            for _ in range(40)
        ]
        for axes in examples:
            for midpoints in (False, True):
                for limit in (1, 2, 5, 16, 40):
                    with self.subTest(
                        axes=[axis.values for axis in axes],
                        midpoint=midpoints,
                        limit=limit,
                    ):
                        self.assertEqual(
                            pairs.plan(axes, limit, midpoints),
                            reference_plan(axes, limit, midpoints),
                        )

    def test_cover_differential(self):
        randomizer = random.Random(2466)
        examples = [
            {},
            {str(i): 1 << i for i in range(12)},
            {f"root{i:02}": 1 << (i % 8) for i in range(16)},
            {"a": 3, "b": 3, "c": 3},
            {"a": 0, "b": 5},
        ]
        examples += [
            {
                f"id{i:02}": randomizer.randrange(256)
                for i in range(randomizer.randrange(1, 10))
            }
            for _ in range(200)
        ]
        for masks in examples:
            for threshold in (1, 2, 3, 5):
                with self.subTest(masks=masks, threshold=threshold):
                    self.assertEqual(
                        suite.minimum_cover(masks, threshold),
                        reference_cover(masks, threshold),
                    )
