"""Controls for the offline one-attempt receiver."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import attempt
import resident


def packet(base, *rounds):
    doc = [hashlib.sha256(base).hexdigest(), *rounds]
    return json.dumps(doc, ensure_ascii=False, separators=(",", ":")).encode()


class Attempt(unittest.TestCase):
    def test_independent_attempts_and_utf8_byte_ranges(self):
        base = "aébc".encode()
        first = packet(base, [[1, 3, "東京"], [3, 4, ""], [5, 5, "\n"]])
        second = packet(base, [[3, 5, "\x00"]])
        candidate = attempt.restore(base, first)
        self.assertEqual(candidate, "a東京c\n".encode())
        self.assertEqual(attempt.restore(base, second), "aé\x00".encode())
        with self.assertRaises(ValueError):
            attempt.restore(candidate, second)
        self.assertEqual(attempt.restore(base, first), candidate)

    def test_one_canonical_envelope_only(self):
        base = b"abc"
        edits = [[0, 1, "é"]]
        good = packet(base, edits)
        for raw in (
            packet(base),
            packet(base, edits, edits),
            packet(b"abd", edits),
            good + b"\n",
            good + good,
            good.replace(b",", b", "),
            good.replace(b'["', b'["sha256:', 1),
            good.replace("é".encode(), b"\\u00e9"),
            good.replace(b"[0,", b"[-0,"),
            good.replace("é".encode(), b"\\ud800"),
            b"[" * 2000 + b"]" * 2000,
            b"\xff",
        ):
            with self.subTest(raw=raw[:90]), self.assertRaises(ValueError):
                attempt.restore(base, raw)

    def test_shared_range_and_round_limits(self):
        base = "éxy".encode()
        for edits in (
            [],
            [[1, 2, ""]],
            [[0, 1, ""]],
            [[0, 3, ""], [2, 4, ""]],
            [[2, 2, "a"], [2, 3, "b"]],
            [[3, 4, ""], [0, 2, ""]],
            [[True, 2, ""]],
            [[0, 5, ""]],
            [[0, 2, 3]],
        ):
            with self.subTest(edits=edits), self.assertRaises(ValueError):
                attempt.restore(base, packet(base, edits))
        edits = [[i, i + 1, ""] for i in range(129)]
        base = b"x" * 129
        self.assertEqual(attempt.restore(base, packet(base, edits[:128])), b"x")
        with self.assertRaises(ValueError):
            attempt.restore(base, packet(base, edits))

    def test_base_request_and_output_bounds(self):
        limit = resident.MAX_SOURCE
        full = b"x" * limit
        self.assertEqual(
            attempt.restore(full, packet(full, [[0, 1, "y"]])), b"y" + full[1:]
        )
        for base, raw in (
            (full, packet(full, [[limit, limit, "y"]])),
            (full + b"x", packet(full + b"x", [[0, 1, ""]])),
            (b"", b" " * (resident.MAX_FRAME + 1)),
            (b"\xff", packet(b"\xff", [[0, 1, ""]])),
        ):
            with self.assertRaises(ValueError):
                attempt.restore(base, raw)

    def test_cli_writes_only_exact_candidate_to_stdout(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root).resolve() / "base.spx"
            path.write_bytes(b"abc")
            cmd = [sys.executable, "-IB", attempt.__file__, "--base", path]
            raw = packet(b"abc", [[0, 1, "z"]])
            for wire, code, output in [(raw, 0, b"zbc"), (raw + b"\n", 2, b"")]:
                result = subprocess.run(cmd, input=wire, capture_output=True, timeout=10)
                self.assertEqual((result.returncode, result.stdout), (code, output))
                self.assertEqual(bool(result.stderr), code != 0)
                self.assertEqual(path.read_bytes(), b"abc")
                self.assertEqual(list(path.parent.iterdir()), [path])


if __name__ == "__main__":
    unittest.main()
