"""Fresh fixed-specification comparisons and independent receipt replay."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import behavior_batch as b
from test_prove_live import SPX, Z3, source


class Retention(unittest.TestCase):
    def test_exact_budget_inventory_conflict_and_compiler(self):
        with patch.object(b.batch, "MAX_RETAINED", 3):
            graphs = b.batch._Graphs("cli", b"before", [b"a", b"a"])
        graphs.record("cli", "id", b"before", b"xx")
        graphs.record("cli", "id", b"before", b"xx")
        with self.assertRaisesRegex(ValueError, "inventory drift"):
            graphs.finish("id")
        for compiler, tool, text, raw in (
            ("other", "id", b"a", b"x"),
            ("cli", "other", b"before", b"xx"),
            ("cli", "id", b"before", b"x"),
            ("cli", "id", b"b", b"x"),
            ("cli", "id", b"a", b"xx"),
        ):
            with self.assertRaises(ValueError):
                graphs.record(compiler, tool, text, raw)
        graphs.record("cli", "id", b"a", b"x")
        with self.assertRaisesRegex(ValueError, "inventory drift"):
            graphs.finish("changed")
        items = graphs.finish("id")
        self.assertEqual(items[b"a"], (b"x", "id"))
        with self.assertRaises(TypeError):
            items[b"a"] = b"changed", "id"

    def test_recheck_every_binding_without_fallback(self):
        graphs = {b"src": (b"graph", "compiler")}
        nodes = {"fn": {"persistent": True}}
        proof = dict(
            authority="none",
            compiler="compiler",
            source=b.review.digest(b"src"),
            graph=b.review.digest(b"graph"),
            revision="version",
            other="metadata",
            rows=[dict(id="fn")],
        )

        def check(data):
            return b.snapshot(None, b"src", data, "compiler", graphs)

        with (
            patch.object(b.review, "compile_snapshot", side_effect=AssertionError),
            patch.object(
                b.impact,
                "checked",
                return_value=({"revision": "version"}, nodes, "metadata"),
            ),
        ):
            self.assertIs(check(proof), nodes)
            for key in proof:
                with self.assertRaisesRegex(ValueError, "graph drift"):
                    check({**proof, key: [] if key == "rows" else "new"})
            nodes["fn"]["persistent"] = False
            with self.assertRaisesRegex(ValueError, "graph drift"):
                check(proof)
            graphs.clear()
            with self.assertRaisesRegex(ValueError, "missing retained graph"):
                check(proof)

    def test_failed_transaction_does_not_release_inventory(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            before = root / "base.spx"
            before.write_bytes(b"before")
            with (
                patch.object(b.batch.ps, "Session") as create,
                patch.object(
                    b.batch, "assemble", return_value={"rows": [[0, "a", 0, 0]]}
                ),
                patch.object(b.batch._Graphs, "finish", side_effect=AssertionError),
            ):
                session = create.return_value
                session.source = b"before"
                session.preview_batch.side_effect = lambda _: before.write_bytes(
                    b"changed"
                )
                with self.assertRaisesRegex(ValueError, "batch drift"):
                    b.batch._run(
                        None, before, [before], root, graph_batch=False, retain=True
                    )

    def test_replay_can_never_open_retention(self):
        with self.assertRaisesRegex(ValueError, "invalid graph retention"):
            b.batch._run(
                None, None, [], None, verify="x", graph_batch=True, retain=True
            )
        for key in ("reuse_graphs", "graph_batch"):
            with self.assertRaisesRegex(ValueError, "invalid graph options"):
                b.generate(None, None, [], None, None, **{key: 1})


@unittest.skipUnless(SPX and Z3, "requires graph batch compiler and solver")
class LiveRetention(unittest.TestCase):
    def test_equivalent_proposals_replay_and_refuse_forgery(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            before, after, prior = [
                root / n for n in ("base.spx", "edit.spx", "receipt.json")
            ]
            before.write_text(source())
            after.write_text(source(body="0 + 0"))
            args = Path(SPX), before, [after, after], root
            with patch.object(
                b.review, "compile_snapshot", wraps=b.review.compile_snapshot
            ) as graph:
                expected = b.run(*args)
                self.assertEqual(graph.call_count, 4)
                graph.reset_mock()
                self.assertEqual(b.run(*args, reuse_graphs=True), expected)
                self.assertEqual(graph.call_count, 2)
                graph.reset_mock()
                self.assertEqual(
                    b.run(*args, reuse_graphs=True, graph_batch=True), expected
                )
                self.assertEqual(graph.call_count, 1)
            code, wire = expected
            self.assertEqual(code, 0)
            doc = json.loads(wire)
            prior.write_bytes(wire)
            self.assertEqual(
                b.run(*args, compact=True, reuse_graphs=True, graph_batch=True),
                b.render(doc, True),
            )
            with (
                patch.object(b.batch, "MAX_RETAINED", 0),
                patch.object(b, "snapshot", side_effect=AssertionError),
                self.assertRaisesRegex(ValueError, "retained graph limit"),
            ):
                b.run(*args, reuse_graphs=True)
            with (
                patch.object(b.batch, "_Graphs", side_effect=AssertionError),
                patch.object(
                    b.batch.ps.batch_graphs, "invoke", side_effect=AssertionError
                ),
                patch.object(
                    b.preview_edit, "generate", wraps=b.preview_edit.generate
                ) as cold,
            ):
                result = b.run(
                    *args,
                    verify=prior,
                    compact=True,
                    reuse_graphs=True,
                    graph_batch=True,
                )
                self.assertEqual(cold.call_count, 2)
                self.assertEqual(result, b.render(doc, True))
            doc["decisions"][1] = 3
            prior.write_bytes(b.review.encode(doc))
            out = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    b.__file__,
                    "--compiler",
                    SPX,
                    "--scratch",
                    root,
                    "--before",
                    before,
                    "--after",
                    after,
                    "--after",
                    after,
                    "--graph-batch",
                    "--reuse-graphs",
                    "--verify",
                    prior,
                ],
                capture_output=True,
                timeout=100,
            )
            self.assertEqual((out.returncode, out.stdout), (2, b""))
            self.assertIn(b"stale or oversized behavior receipt", out.stderr)
