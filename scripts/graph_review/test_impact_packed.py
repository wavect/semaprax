"""Packed impact briefs preserve their named projection and receipt binding."""

import io
import json
import sys
import unittest
from unittest.mock import patch

import impact
import review


def fixture():
    witness = {"seed": "leaf", "distance": 1, "next": "leaf"}
    roots = [
        {"id": f"root.{i:02}é", "selected": True, "old": witness, "new": None}
        for i in range(12)
    ]
    return review.encode(
        {
            "before": {"source": "s1", "graph": "g1", "revision": "r1"},
            "after": {"source": "s2", "graph": "g2", "revision": "r2"},
            "compiler": "compiler",
            "inventory": "inventory",
            "inventory_empty": False,
            "noncall_change": False,
            "total": 13,
            "selected": 12,
            "unselected": 1,
            "roots": roots
            + [{"id": "unselected", "selected": False, "old": None, "new": None}],
        }
    )


def unpack(value):
    (
        schema,
        authority,
        receipt,
        before,
        after,
        compiler,
        inventory,
        empty,
        changed,
        total,
        selected,
        unselected,
        omitted,
        rows,
    ) = value

    def snap(row):
        return dict(zip(("source", "graph", "revision"), row))

    def witness(row):
        return None if row is None else dict(zip(("seed", "distance", "next"), row))

    expanded = []
    for row in rows:
        if isinstance(row, str):
            expanded.append(dict(expanded[-1], id=row))
        else:
            key, old, new = row
            expanded.append(
                dict(id=key, selected=True, old=witness(old), new=witness(new))
            )

    return {
        "schema": "semaprax.checked-call-impact-brief.v1",
        "authority": authority,
        "receipt": receipt,
        "before": snap(before),
        "after": snap(after),
        "compiler": compiler,
        "inventory": inventory,
        "inventory_empty": empty,
        "noncall_change": changed,
        "total": total,
        "selected": selected,
        "unselected": unselected,
        "omitted": omitted,
        "roots": expanded,
    }


class PackedImpact(unittest.TestCase):
    def test_runs_reset_when_either_witness_changes(self):
        data = json.loads(fixture())
        rows = data["roots"]
        rows[3]["new"] = rows[3]["old"]
        rows[4]["old"] = None
        rows[5]["old"] = None
        full = review.encode(data)
        packed = json.loads(impact.packed_brief(full, 4096))
        self.assertEqual(
            [type(x) for x in packed[-1][:7]], [list, str, str, list, list, str, list]
        )
        self.assertEqual(unpack(packed), json.loads(impact.brief(full, 4096)))

    def test_removed_added_and_unaffected_roots(self):
        from test_review import function, graph

        old = graph(function("a"), function("gone"))
        new = graph(function("a"), function("new"))
        for roots in ([], ["a"], ["new", "gone", "a"]):
            full = impact.compare(
                review.encode(old),
                b"before",
                review.encode(new),
                b"after",
                "compiler",
                review.encode(roots),
            )
            packed = impact.packed_brief(full, 4096)
            self.assertEqual(
                unpack(json.loads(packed)), json.loads(impact.brief(full, 4096))
            )

    def test_roundtrip_exact_prefix_and_budget(self):
        full = fixture()
        named = json.loads(impact.brief(full, review.MAX_REPORT))
        whole = impact.packed_brief(full, review.MAX_REPORT)
        self.assertEqual(json.loads(whole)[0], "semaprax.checked-call-impact-packed.v1")
        self.assertEqual(unpack(json.loads(whole)), named)
        minimum = None
        seen = set()
        for budget in range(1, len(whole) + 1):
            try:
                encoded = impact.packed_brief(full, budget)
            except ValueError:
                self.assertIsNone(minimum)
                continue
            if minimum is None:
                minimum = budget
            self.assertLessEqual(len(encoded), budget)
            self.assertEqual(encoded, impact.packed_brief(full, budget))
            packed = json.loads(encoded)
            count = len(packed[13])
            seen.add(count)
            expected = dict(named, roots=named["roots"][:count], omitted=12 - count)
            self.assertEqual(unpack(packed), expected)
            if count < 12:
                next_size = len(
                    review.encode(
                        packed[:12]
                        + [11 - count, packed[13] + [json.loads(whole)[13][count]]]
                    )
                )
                self.assertGreater(next_size, budget)
        self.assertEqual(seen, set(range(13)))
        for budget in (0, True, review.MAX_REPORT + 1):
            with self.assertRaises(ValueError):
                impact.packed_brief(full, budget)

    def test_verify_precedes_render_and_packed_requires_budget(self):
        full = fixture()
        args = [
            "impact",
            "--compiler",
            "compiler",
            "--before",
            "old",
            "--after",
            "new",
            "--roots",
            "roots",
        ]
        stdout = type("Output", (), {"buffer": io.BytesIO()})()
        with (
            patch.object(sys, "argv", args + ["--packed"]),
            patch.object(sys, "stdout", stdout),
            patch.object(sys, "stderr", io.StringIO()),
            patch.object(impact, "generate") as generate,
        ):
            self.assertEqual(impact.main(), 1)
            generate.assert_not_called()
        with (
            patch.object(
                sys,
                "argv",
                args + ["--verify", "receipt", "--packed", "--max-bytes", "4096"],
            ),
            patch.object(sys, "stdout", stdout),
            patch.object(sys, "stderr", io.StringIO()),
            patch.object(review, "read", return_value=b"stale"),
            patch.object(impact, "generate", return_value=full),
            patch.object(impact, "packed_brief") as render,
        ):
            self.assertEqual(impact.main(), 1)
            render.assert_not_called()
            self.assertEqual(stdout.buffer.getvalue(), b"")
        with (
            patch.object(
                sys,
                "argv",
                args + ["--verify", "receipt", "--packed", "--max-bytes", "4096"],
            ),
            patch.object(sys, "stdout", stdout),
            patch.object(review, "read", return_value=full),
            patch.object(impact, "generate", return_value=full),
        ):
            self.assertEqual(impact.main(), 0)
            self.assertEqual(
                json.loads(stdout.buffer.getvalue())[2], review.digest(full)
            )
