"""Incremental body sessions must agree byte for byte with independent proofs."""

from collections import Counter
from contextlib import contextmanager
import importlib.util
import os
from pathlib import Path
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch

import body_replay
import edit_packet
import preview_edit
import preview_session
import prove_body
import review

SPX = os.environ.get("SPX")
Z3 = importlib.util.find_spec("z3") is not None
VERA = Path(__file__).resolve().parents[2] / "benchmarks/cross-language-v1/vera"


@unittest.skipUnless(Z3, "optional z3-solver required")
class CacheTests(unittest.TestCase):
    def setUp(self):
        self.cache = prove_body._ProofCache()
        self.node = dict(
            id="a",
            kind="function",
            persistent=True,
            calls=[],
            effects=[],
            params=[],
            result_id="r",
            return_type_id="i64",
            result=dict(id="r", type_id="i64", ownership_mode="value"),
            requires_graph=[],
            ensures_graph=[
                dict(kind="bool", type_id="bool", ownership_mode="value", value=True)
            ],
            body=dict(kind="int", type_id="i64", ownership_mode="value", value="1"),
        )

    def prove(self, identity="a", scope="tools", **fields):
        node = {**self.node, "id": identity, **fields}
        return self.cache.prove(scope, identity, node)

    def test_exact_key_and_private_rows(self):
        self.prove()["obligations"].clear()
        result = self.prove()
        self.assertEqual(len(result["obligations"]), 3)
        result["status"] = "refuted"
        self.assertEqual(self.prove()["status"], "proved")
        self.prove("b")
        self.prove(scope="new tool")
        self.prove(body=dict(self.node["body"], id="new expression"))
        self.prove(requires_graph=self.node["ensures_graph"])
        self.assertEqual((self.cache.proofs, self.cache.hits), (5, 2))

    def test_dependent_open_and_refuted_rows_are_never_reused(self):
        for fields, expected in (
            (dict(calls=["another"]), "proved"),
            (dict(persistent=False), "proved"),
            (dict(effects=["net"]), "incomplete"),
            (dict(ensures_graph=[]), "incomplete"),
            (dict(requires_graph=[{}]), "incomplete"),
            (
                dict(ensures_graph=[dict(self.node["ensures_graph"][0], value=False)]),
                "refuted",
            ),
        ):
            for _ in range(2):
                self.assertEqual(self.prove(**fields)["status"], expected)
        self.assertEqual((self.cache.hits, self.cache.bytes), (0, 0))

    def test_count_lru_and_byte_eviction(self):
        with patch.object(prove_body, "MAX_CACHE_ENTRIES", 2):
            for identity in "abacb":
                self.prove(identity)
            self.assertEqual((self.cache.hits, self.cache.evictions), (1, 2))
            self.assertEqual(self.cache.stats()["entries"], 2)
        size = self.cache.bytes // 2
        self.cache = prove_body._ProofCache()
        with patch.object(prove_body, "MAX_CACHE_BYTES", size):
            self.prove("a")
            self.prove("b")
            self.prove("too-large")
            self.prove("b")
            self.assertEqual((self.cache.hits, self.cache.evictions), (1, 1))
            self.assertEqual(self.cache.bytes, size)


@contextmanager
def work_counts():
    """Observe actual engine calls without substituting a proof or graph."""
    import body_proof

    tracked = {
        review.compile_snapshot.__code__: "graphs",
        body_proof.prove.__code__: "proofs",
        body_replay.replay.__code__: "replays",
    }
    counts = Counter()

    def observe(frame, event, arg):
        if event == "call" and frame.f_code in tracked:
            counts[tracked[frame.f_code]] += 1

    saved = sys.getprofile()
    try:
        sys.setprofile(observe)
        yield counts
    finally:
        sys.setprofile(saved)


@unittest.skipUnless(SPX and Z3, "set SPX and install z3-solver")
class LiveIncremental(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name).resolve()
        self.addCleanup(setattr, tempfile, "tempdir", tempfile.tempdir)
        tempfile.tempdir = str(root)
        self.compiler = Path(SPX)
        self.before, self.after = root / "saved.spx", root / "edit.spx"
        self.fixtures = runpy.run_path(str(VERA / "measure.py"))["fixtures"]("semaprax")
        self.old = self.fixtures["identity"]
        self.before.write_bytes(self.old)
        self.session = preview_session.Session(
            self.compiler, self.before, "body", root, incremental=True
        )

    def preview(self, new, **options):
        return self.session.preview(
            edit_packet.pack(self.old, new), self.session.version + 1, **options
        )

    def cold(self, new):
        self.after.write_bytes(new)
        return preview_edit.generate(self.compiler, self.before, self.after, "body")

    def assert_matches(self, new, proofs, replays=0):
        cold = self.cold(new)
        for compact in (False, True):
            with work_counts() as counts:
                response = self.preview(new, compact=compact)
            self.assertEqual(
                response,
                (
                    preview_edit.EXIT[cold["status"]],
                    preview_edit.render(cold, compact, review.MAX_REPORT, None),
                ),
            )
            self.assertEqual(counts["graphs"], 1 + replays)
            self.assertEqual(counts["replays"], replays)
            expected = (
                proofs
                if not compact
                else sum(row["status"] != "proved" for row in cold["after"]["rows"])
            )
            self.assertEqual(counts["proofs"], expected)
        return cold

    def test_edits_and_cold_verification(self):
        self.assertEqual(self.session.stats["graphs"], 1)
        self.assertEqual(self.session.stats["proofs"], 2)
        self.assert_matches(self.old, 0)
        self.assert_matches(self.old.replace(b"    x\n", b"    x + 0\n"), 1)
        self.assert_matches(self.old.replace(b"result == x", b"result >= x"), 1)
        self.assert_matches(self.old.replace(b"probe.score", b"probe.other"), 1)
        self.assert_matches(self.old.replace(b"module probe", b"module other"), 2)
        cold = self.assert_matches(self.fixtures["wrong_body"], 1, replays=1)
        prior = review.encode(cold)
        stats = self.session.stats
        with work_counts() as counts:
            code, wire = self.preview(self.fixtures["wrong_body"], prior=prior)
        self.assertEqual((code, wire), (3, prior))
        self.assertEqual(counts, {"graphs": 5, "proofs": 4, "replays": 1})
        self.assertEqual(self.session.stats, stats)
        with self.assertRaisesRegex(ValueError, "stale receipt"):
            self.preview(self.old, prior=prior)

    def test_comparison_hits_cannot_mask_failed_body_or_stale_replay(self):
        self.preview(self.old)
        stats = self.session.stats
        broken = self.fixtures["wrong_body"]
        with self.assertRaisesRegex(ValueError, "response limit"):
            self.preview(broken, max_bytes=1)
        self.assertEqual(self.session.stats, stats)
        code, raw = self.preview(broken)
        self.assertEqual(code, 3)
        self.assertEqual(raw, review.encode(self.cold(broken)))
        self.assertGreater(self.session.stats["contract_hits"], stats["contract_hits"])
        stats = self.session.stats
        with self.assertRaisesRegex(ValueError, "stale receipt"):
            self.preview(self.old, prior=raw)
        self.assertEqual(self.session.stats, stats)

    def test_callers_always_rechecked(self):
        new = self.old.replace(b"    0\n", b"    score(0)\n")
        report = self.assert_matches(new, 1)
        self.assertEqual(report["after"]["status"], "incomplete")
        self.assert_matches(new.replace(b"    x\n", b"    x + 0\n"), 2)

    def test_failed_requests_do_not_seed_cache(self):
        stats = self.session.stats
        with self.assertRaises(TypeError):
            stats["hits"] = 20
        self.session.cached[0]["rows"].clear()
        new = self.old.replace(b"    x\n", b"    x + 0\n")
        with self.assertRaisesRegex(ValueError, "response limit"):
            self.preview(new, max_bytes=1)
        with self.assertRaisesRegex(ValueError, "graph refused"):
            self.preview(b"invalid")
        self.assertEqual(stats, self.session.stats)
        self.assert_matches(new, 1)
        self.session.ids["engine"]["solver"]["bindings"] = "changed"
        with self.assertRaisesRegex(ValueError, "input or tool drift"):
            self.preview(new)


if __name__ == "__main__":
    unittest.main()
