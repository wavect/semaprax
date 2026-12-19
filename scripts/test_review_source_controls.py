"""Focused checks for source control review."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from review_source_controls import MAX_BYTES, MAX_ROWS, Refusal, review


class SourceControls(unittest.TestCase):
    def test_positions_in_comments_and_literals(self):
        source = "// 😀\u202eab\r\n'π'\u200d\rx\u0000"
        data = source.encode()
        result = review(data)
        self.assertEqual(result["total"], 4)
        self.assertIsNone(result["next"])
        self.assertEqual(
            result["rows"],
            [
                dict(code="U+202E", kind="direction", bytes=[7, 10], scalar=[1, 5], utf16=[0, 5]),
                dict(code="U+200D", kind="format", bytes=[18, 21], scalar=[2, 4], utf16=[1, 3]),
                dict(code="U+000D", kind="control", bytes=[21, 22], scalar=[2, 5], utf16=[1, 4]),
                dict(code="U+0000", kind="control", bytes=[23, 24], scalar=[2, 7], utf16=[2, 1]),
            ],
        )
        for row in result["rows"]:
            a, b = row["bytes"]
            self.assertEqual(ord(data[a:b].decode()), int(row["code"][2:], 16))

    def test_coverage_and_no_normalization(self):
        self.assertEqual(review("π á 𝑥 数据 😀\r\n\t\\u{202e}".encode())["total"], 0)
        data = '// \ufeff\n"👩\u200d💻\u2066\u2069\u2028\u2029\u0085\u00ad"'.encode()
        self.assertEqual(
            [x["kind"] for x in review(data)["rows"]],
            [
                "format",
                "format",
                "direction",
                "direction",
                "separator",
                "separator",
                "control",
                "format",
            ],
        )

    def test_resume_and_limits(self):
        data = ("\u2067" * 131).encode()
        doc = review(data, MAX_ROWS)
        rows = list(doc["rows"])
        self.assertEqual(len(rows), 64)
        cursor = doc["next"]
        with self.assertRaisesRegex(Refusal, "stale_source"):
            review(data + b".", 1, cursor)
        for token in ("bad", cursor.split(":")[0] + ":131"):
            with self.assertRaisesRegex(Refusal, "invalid_cursor"):
                review(data, 1, token)
        while doc["next"]:
            doc = review(data, 17, doc["next"])
            rows.extend(doc["rows"])
        self.assertEqual([r["bytes"][0] for r in rows], list(range(0, len(data), 3)))
        for limit in [0, MAX_ROWS + 1, True]:
            with self.assertRaises(Refusal):
                review(data, limit)
        for bad in [b"\xff", b"x" * (MAX_BYTES + 1)]:
            with self.assertRaises(Refusal):
                review(bad)

    def test_cli_never_echoes_source_or_path(self):
        def run(*args, stdin=b""):
            proc = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    str(Path(__file__).with_name("review_source_controls.py")),
                    *args,
                ],
                input=stdin,
                capture_output=True,
                timeout=10,
            )
            self.assertFalse(proc.stderr)
            self.assertNotIn(b"secret", proc.stdout)
            self.assertTrue(proc.stdout.isascii())
            return proc.returncode, json.loads(proc.stdout)

        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "secret.spx"
            self.assertEqual(run(str(p))[0], 2)
            payload = '// secret\n"hidden\u202e"'.encode()
            p.write_bytes(payload)
            result = run(str(p))
            self.assertEqual(result, run("-", stdin=payload))
            self.assertEqual(result[0], 1)
            self.assertEqual(p.read_bytes(), payload)
            self.assertEqual(run("-", stdin=b"safe")[0], 0)
            self.assertEqual(run("-", "--limit", "secret")[0], 2)
            self.assertEqual(run("-", stdin=b"\xff")[0], 2)


if __name__ == "__main__":
    unittest.main()
