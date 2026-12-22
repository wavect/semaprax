"""Diagnostic matching, hostile compiler replies and live read-only replay."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import repair_chain as chain

SPX = os.environ.get("SPX")
GOOD = b'module demo;\n@id("app.main") fn main() -> i64 { 0 }\n'


def diagnostic(start, end, message="same"):
    return dict(
        code="SPX-P001", severity="error", start=start, end=end, message=message
    )


class Occurrences(unittest.TestCase):
    def compare(self, before, old, after, new):
        edges = chain.common_edges(before, after)
        step, (_, active), _ = chain.observe(
            (before, list(enumerate(old, 1))),
            (after, {"diagnostics": new, "status": "rejected"}),
            edges,
            len(old) + 1,
        )
        return step, [i for i, _ in active]

    def test_consumes_duplicates_once_with_offsets(self):
        before = "π # #".encode()
        after = "🍎 # #".encode()
        old = [diagnostic(0, 2), diagnostic(3, 4), diagnostic(3, 4), diagnostic(5, 6)]
        new = [
            diagnostic(7, 8),
            diagnostic(5, 6),
            diagnostic(7, 8),
            diagnostic(5, 6, "different"),
        ]
        step, ids = self.compare(before, old, after, new)
        self.assertEqual(step["edges"], (0, 4))
        self.assertEqual(step["touched"], [1])
        self.assertEqual(step["absent"], [3])
        self.assertEqual(ids, [4, 2, 5, 6])
        self.assertEqual(
            step["new"],
            [[5, "SPX-P001", "error", 7, 8], [6, "SPX-P001", "error", 5, 6]],
        )

    def test_ambiguous_duplicates_and_empty_ranges(self):
        row = diagnostic(1, 2)
        step, ids = self.compare(b"[aa]", [row, diagnostic(2, 3)], b"[a]", [row])
        self.assertEqual(step["edges"], (1, 1))
        self.assertEqual((step["touched"], ids), ([1, 2], [3]))
        self.assertEqual(chain.common_edges("xñ".encode(), "xØ".encode()), (1, 0))
        self.assertIsNone(chain.rebase(1, 1, 2, 1, (1, 1)))
        self.assertEqual(chain.rebase(2, 2, 2, 0, (2, 0)), (2, 2))
        self.assertEqual(chain.rebase(1, 2, 2, 1, (1, 1)), (2, 3))
        self.assertEqual(chain.rebase(0, 1, 2, 1, (1, 1)), (0, 1))

    def test_invalid_budget(self):
        with self.assertRaisesRegex(ValueError, "buffer count"):
            chain.run(None, [None] * 17)


class SuggestionControls(unittest.TestCase):
    def test_invalid_edits(self):
        code = "SPX-P001"
        a, b = [0, 2, "//", code], [3, 4, "//", code]
        for edits in [
            [],
            [b, a],
            [a, a],
            [a, [2, 3, "x", code]],
            [[False, 2, "x", code]],
            [[0, 1, "x", code]],
            [[0, 2, "π", code]],
            [[1, 2, "x", code]],
            [[0, 5, "x", code]],
            [[0, 2, "x", "unknown"]],
            [[0, 2, "x"]],
            [a] * 129,
        ]:
            with self.subTest(edits=edits), self.assertRaises(ValueError):
                chain.rebuild("π #".encode(), edits)
        self.assertEqual(chain.rebuild("π #".encode(), [a, b]), b"// //")
        with (
            patch.object(chain.rc, "LIMIT", 4),
            self.assertRaisesRegex(ValueError, "candidate limit"),
        ):
            chain.rebuild(b"# hi", [[0, 1, "//", code]])

    def test_hostile_suggestion_or_preview(self):
        digest = chain.review.digest(b"// hi")
        proposal = dict(
            status="rejected",
            outcome="checked",
            rounds=1,
            candidate_sha256=digest,
            candidate_warnings=0,
            edits=[[0, 1, "//", "SPX-P001"]],
        )
        preview = dict(
            status="valid", candidate_sha256=digest, source="// hi", warnings=0
        )
        for changes, other, final in [
            (dict(outcome="unsupported"), {}, "valid"),
            (dict(rounds=True), {}, "valid"),
            (dict(candidate_sha256="wrong"), {}, "valid"),
            (dict(candidate_warnings=False), {}, "valid"),
            ({}, dict(source="// another"), "valid"),
            ({}, dict(candidate_sha256="stale"), "valid"),
            ({}, dict(warnings=1), "valid"),
            ({}, {}, "rejected"),
        ]:
            with (
                self.subTest(changes=changes, other=other, final=final),
                (
                    patch.object(
                        chain.rc,
                        "invoke",
                        side_effect=[proposal | changes, preview | other],
                    )
                ),
                patch.object(
                    chain.rc, "check", return_value=dict(status=final, diagnostics=[])
                ),
                self.assertRaises(ValueError),
            ):
                chain.suggestion(None, b"# hi", {"status": "rejected"})


@unittest.skipUnless(SPX, "set SPX to a trusted absolute compiler")
class LiveChain(unittest.TestCase):
    def invoke(self, *args):
        return subprocess.run(
            [sys.executable, "-I", "-B", chain.__file__, "--compiler", SPX, *args],
            capture_output=True,
            timeout=120,
        )

    def test_interrupted_chain_and_stale_replay(self):
        with tempfile.TemporaryDirectory() as d:
            a, b, c, receipt = [Path(d) / n for n in ("a", "b", "c", "receipt")]
            before = GOOD.replace(b" 0 ", b" false ").replace(
                b"@id", "# π note\n@id".encode()
            )
            middle = before.replace(b"#", b"//")
            fixed = middle.replace(b" false ", b" 0 ")
            a.write_bytes(before)
            b.write_bytes(middle)
            c.write_bytes(fixed)
            blocked = self.invoke("--suggest", a, b)
            self.assertEqual(blocked.returncode, 3, blocked.stderr)
            doc = json.loads(blocked.stdout)
            self.assertEqual(doc["suggestion"]["outcome"], "unsupported")
            self.assertNotIn("preview", doc)
            err, later = doc["steps"]
            self.assertEqual(err["new"][0][1], "SPX-P001")
            self.assertEqual(later["touched"], [1])
            self.assertTrue(later["new"])
            self.assertNotEqual(later["new"][0][1], "SPX-P001")
            result = self.invoke("--suggest", a, b, c)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(
                json.loads(result.stdout)["suggestion"]["outcome"], "unchanged"
            )
            receipt.write_bytes(result.stdout)
            replay = self.invoke("--verify", receipt, "--suggest", a, b, c)
            self.assertEqual((replay.returncode, replay.stdout), (0, result.stdout))
            b.write_bytes(middle + b"\n")
            stale = self.invoke("--verify", receipt, "--suggest", a, b, c)
            self.assertEqual((stale.returncode, stale.stdout), (1, b""))
            self.assertEqual(
                [p.read_bytes() for p in (a, b, c)], [before, middle + b"\n", fixed]
            )

    def test_checked_edits_cover_unicode_comments_and_suffix(self):
        before = GOOD.replace(b"@id", "# π note\n# second\n@id".encode()).replace(
            b" 0 ", b" 42i64 "
        )
        target = before.replace(b"#", b"//").replace(b"42i64", b"42")
        with tempfile.TemporaryDirectory() as d:
            a = Path(d) / "a"
            a.write_bytes(before)
            result = self.invoke("--suggest", a)
            self.assertEqual(result.returncode, 3, result.stderr)
            doc = json.loads(result.stdout)
            self.assertEqual(doc["preview"]["source"], chain.review.digest(target))
            self.assertEqual(doc["preview"]["status"], "valid")
            self.assertEqual(
                [e[3] for e in doc["suggestion"]["edits"]],
                ["SPX-P001", "SPX-P001", "SPX-P003"],
            )
            self.assertEqual(a.read_bytes(), before)

    def test_real_repeated_code_then_single_insertions(self):
        before = GOOD.replace(b"{ 0 }", b"{ let a: u8 = 255; let b: u8 = 3; 0 }")
        partial = before.replace(b"255;", b"255u8;")
        with tempfile.TemporaryDirectory() as d:
            a, b = Path(d) / "a", Path(d) / "b"
            a.write_bytes(before)
            b.write_bytes(partial)
            doc = chain.run(Path(SPX), [a, b], suggest=True)
            first, second = doc["steps"]
            self.assertEqual(
                first["new"],
                [
                    [1, "SPX-T232", "error", 60, 63],
                    [2, "SPX-T232", "error", 77, 78],
                ],
            )
            self.assertEqual(second["absent"], [1])
            self.assertEqual(second["new"], [])
            self.assertEqual(second["remaining"], 1)
            self.assertEqual(doc["suggestion"]["edits"], [[80, 80, "u8", "SPX-T232"]])
            self.assertEqual(doc["preview"]["absent"], [2])
            self.assertEqual(doc["preview"]["status"], "valid")
            self.assertEqual(b.read_bytes(), partial)

    def test_bad_evidence_and_bad_bytes_emit_nothing(self):
        with tempfile.TemporaryDirectory() as d:
            a, receipt = Path(d) / "a", Path(d) / "receipt"
            a.write_bytes(GOOD)
            original = self.invoke(a)
            self.assertEqual(original.returncode, 0, original.stderr)
            doc = json.loads(original.stdout)
            doc["steps"][0]["remaining"] = 1
            receipt.write_bytes(chain.review.encode(doc))
            tamper = self.invoke("--verify", receipt, a)
            self.assertEqual((tamper.returncode, tamper.stdout), (1, b""))
            for data in (b"\xff", b"x" * (chain.rc.LIMIT + 1)):
                a.write_bytes(data)
                result = self.invoke(a)
                self.assertEqual((result.returncode, result.stdout), (1, b""))
                self.assertEqual(a.read_bytes(), data)


class EdgeOracle(unittest.TestCase):
    def test_all_short_single_replacements(self):
        from itertools import product

        words = ["".join(w) for n in range(4) for w in product("πa", repeat=n)]
        for a, b in product(words, repeat=2):
            if a == b:
                continue
            n = min(len(a), len(b))
            possible = [
                (i, j)
                for i in range(n + 1)
                for j in range(n + 1 - i)
                if a[:i] == b[:i] and a[len(a) - j :] == b[len(b) - j :]
            ]
            most = max(i + j for i, j in possible)
            best = [(i, j) for i, j in possible if i + j == most]
            left, right = min(i for i, _ in best), min(j for _, j in best)
            self.assertEqual(
                chain.common_edges(a.encode(), b.encode()),
                (len(a[:left].encode()), len(a[len(a) - right :].encode())),
                (a, b),
            )
