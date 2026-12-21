"""Sweep matches independent structured reviews without packet expansion."""

import os
from pathlib import Path
import unittest

import linked_matrix as matrix
import linked_review as cli
import linked_sweep as sweep
from test_linked_nested import SOURCE


def wide_doc(inputs=16, outputs=64):
    fields = [f"f{i:02}" for i in range(outputs)]
    return dict(
        schema="semaprax.linked-hir.v2",
        project=None,
        types={"out": dict(kind="record", fields=fields)},
        functions=[
            dict(
                id="root",
                params=[f"p{i}" for i in range(inputs)],
                param_types=["scalar"] * inputs,
                result="out",
                body=dict(
                    kind="record",
                    id="body",
                    type="out",
                    fields=[
                        dict(
                            field=f,
                            value=dict(
                                kind="place",
                                id=f"v{i}",
                                root=f"p{i % inputs}",
                                fields=[],
                            ),
                        )
                        for i, f in enumerate(fields)
                    ],
                ),
            )
        ],
    )


class Sweep(unittest.TestCase):
    def test_wide_axes_and_shared_traversal(self):
        doc = wide_doc()
        result = sweep.sweep(doc, "root", {"kind": "return"})
        self.assertEqual((len(result["sources"]), len(result["sinks"])), (16, 64))
        self.assertEqual(
            [row["findings"][0]["source"] for row in result["rows"]],
            [i % 16 for i in range(64)],
        )
        with self.assertRaisesRegex(ValueError, "derived policy size"):
            matrix.derive(
                doc,
                dict(
                    schema="semaprax.linked-matrix-policy.v1",
                    root="root",
                    sink={"kind": "return"},
                ),
            )

    def test_limits(self):
        with self.assertRaisesRegex(ValueError, "source limit"):
            sweep.axes(wide_doc(inputs=17), "root", {"kind": "return"})
        with self.assertRaisesRegex(ValueError, "question limit|field width"):
            sweep.axes(wide_doc(outputs=65), "root", {"kind": "return"})


@unittest.skipUnless(
    os.environ.get("SPX_LINKED_HIR") and os.environ.get("SEMAPRAX_AUDIT_SCRATCH"),
    "adapter required",
)
class Live(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.checked = cli.checked(
            Path(os.environ["SPX_LINKED_HIR"]),
            SOURCE,
            Path(os.environ["SEMAPRAX_AUDIT_SCRATCH"]),
            structured=True,
        )

    def compare(self, root, sink):
        doc = self.checked[0]
        got = sweep.sweep(doc, root, sink, require_visit=False)
        for selector, row in zip(got["sinks"], got["rows"], strict=True):
            policy = dict(
                schema="semaprax.linked-policy.v2",
                root=root,
                sources=got["sources"],
                sink=selector,
            )
            expected = cli.evaluate(self.checked, cli.review.encode(policy))
            self.assertEqual(row, {k: expected[k] for k in ("boundaries", "findings")})
            for k in ("calls", "referenced", "modules", "work"):
                self.assertEqual(got[k], expected[k])
        return got

    def test_nested_return_and_argument(self):
        self.compare("nested.replace", {"kind": "return"})
        self.compare(
            "nested.probe_position_matched",
            dict(kind="argument", function="nested.take", index=0),
        )
        got = self.compare("nested.empty", {"kind": "return"})
        self.assertTrue(any(not row["boundaries"] for row in got["rows"]))
        with self.assertRaisesRegex(ValueError, "not visited"):
            sweep.sweep(self.checked[0], "nested.empty", {"kind": "return"})
