"""Transaction isolation and work counts for incremental sessions."""

import copy
import importlib.util
import os
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import patch

import edit_packet
import preview_edit
import preview_session
import prove_body

SPX = os.environ.get("SPX")
Z3 = importlib.util.find_spec("z3") is not None
VERA = Path(__file__).resolve().parents[2] / "benchmarks/cross-language-v1/vera"


class TransactionCloneTests(unittest.TestCase):
    def test_clone_isolates_order_counters_and_both_caches(self):
        cache = prove_body._ProofCache()
        cache._rows.update([(b"a", b"one"), (b"b", b"two")])
        cache.contracts.rows.update([(b"x", b"first"), (b"y", b"second")])
        cache.bytes, cache.hits, cache.evictions = 8, 3, 1
        cache.contracts.bytes, cache.contracts.hits = 13, 2
        original = copy.deepcopy(cache)
        pending = cache.clone()
        self.assertIs(pending._rows[b"a"], cache._rows[b"a"])
        self.assertIs(pending.contracts.rows[b"x"], cache.contracts.rows[b"x"])
        pending._rows.move_to_end(b"a")
        pending._rows.popitem(last=False)
        pending.contracts.rows.move_to_end(b"x")
        pending.contracts.rows.popitem(last=False)
        pending.hits += 1
        pending.evictions += 1
        pending.contracts.hits += 1
        self.assertEqual(list(cache._rows.items()), list(original._rows.items()))
        self.assertEqual(
            list(cache.contracts.rows.items()), list(original.contracts.rows.items())
        )
        self.assertEqual(cache.stats(), original.stats())


@unittest.skipUnless(SPX and Z3, "set SPX and install z3-solver")
class LiveSessionWorkTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.addCleanup(setattr, tempfile, "tempdir", tempfile.tempdir)
        tempfile.tempdir = str(self.root)
        self.old = runpy.run_path(str(VERA / "measure.py"))["fixtures"]("semaprax")[
            "identity"
        ]
        self.new = self.old.replace(b"    x\n", b"    x + 0\n")
        self.before = self.root / "saved.spx"
        self.before.write_bytes(self.old)
        self.session = preview_session.Session(
            Path(SPX).resolve(), self.before, "body", self.root, incremental=True
        )

    def test_two_fresh_tool_inventories_and_baseline_isolation(self):
        baseline = self.session.cached
        with patch.object(
            prove_body, "tool_ids", wraps=prove_body.tool_ids
        ) as inventory:
            self.session.preview(edit_packet.pack(self.old, self.new), 0)
        self.assertEqual(inventory.call_count, 2)
        self.assertEqual(self.session.cached, baseline)
        exposed = self.session.cached
        exposed[0]["rows"].clear()
        self.assertEqual(self.session.cached, baseline)

    def test_drift_during_compare_refuses_without_publishing(self):
        baseline = self.session.cached
        stats = dict(self.session.stats)
        original_compare = preview_edit.compare
        original_tools = preview_edit.tools
        drift = []

        def compare(*args, **kwargs):
            result = original_compare(*args, **kwargs)
            drift.append(True)
            return result

        def tools(profile):
            result = original_tools(profile)
            if drift:
                result["driver"] = "changed"
            return result

        with (
            patch.object(preview_edit, "compare", side_effect=compare),
            patch.object(preview_edit, "tools", side_effect=tools),
        ):
            with self.assertRaisesRegex(ValueError, "input or tool drift"):
                self.session.preview(edit_packet.pack(self.old, self.new), 0)
        self.assertTrue(drift)
        self.assertEqual(self.session.version, -1)
        self.assertEqual(dict(self.session.stats), stats)
        self.assertEqual(self.session.cached, baseline)


if __name__ == "__main__":
    unittest.main()
