"""Offline byte-for-byte controls for the independent attempt sender."""

import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import attempt
import resident
import sender
from test_attempt import packet


class Sender(unittest.TestCase):
    def exact(self, base, candidate, edits):
        wire = sender.request(base, candidate)
        self.assertEqual(wire, packet(base, edits))
        self.assertEqual(attempt.restore(base, wire), candidate)
        return wire

    def test_scalars_with_shared_utf8_bytes_and_combining_marks(self):
        for old, new in [("é", "ê"), ("©", "é"), ("😀", "😁"), ("é", "e\u0301")]:
            with self.subTest(old=old, new=new):
                self.exact(
                    ("中" + old + "猫").encode(),
                    ("中" + new + "猫").encode(),
                    [[3, 3 + len(old.encode()), new]],
                )
        self.exact("e\u0301".encode(), "e\u0302".encode(), [[1, 3, "\u0302"]])

    def test_insert_delete_repetition_and_escaped_json(self):
        self.exact(b"aa", b"aaa", [[2, 2, "a"]])
        self.exact(b"aaa", b"aa", [[2, 3, ""]])
        self.exact(b"abc", b"", [[0, 3, ""]])
        text = '"\\\x00\t\r\n'
        self.exact(b"", text.encode(), [[0, 0, text]])
        self.exact(b"abcd", b"ab\ncd", [[2, 2, "\n"]])
        self.exact(b"a\nb", b"ab", [[1, 2, ""]])

    def test_sparse_original_offsets_crlf_and_independent_retries(self):
        middle = b"\r\n" + b"x" * 50 + b"\r\n"
        base = "é".encode() + middle + b"last\r\n"
        end = 2 + len(middle)
        first = self.exact(
            base, "東京".encode() + middle + b"last\n",
            [[0, 2, "東京"], [end + 4, end + 5, ""]],
        )
        second = self.exact(base, base + b"!", [[len(base), len(base), "!"]])
        with self.assertRaises(ValueError):
            attempt.restore(attempt.restore(base, first), second)
        self.assertEqual(sender.request(base, base + b"!"), second)

    def test_wire_cost_counts_json_escapes_and_prefers_one_span_on_ties(self):
        self.exact(b"a\nb", b"A\nB", [[0, 3, "A\nB"]])
        # Two NULs cost twelve wire bytes without adding twelve source bytes.
        self.exact(b"a\n\0\0\nb", b"A\n\0\0\nB", [[0, 1, "A"], [5, 6, "B"]])
        base = b"a\n12345\nb"
        candidate = b"A\n12345\nB"
        single = [[0, len(base), candidate.decode()]]
        sparse = [[0, 1, "A"], [len(base) - 1, len(base), "B"]]
        self.assertEqual(len(packet(base, single)), len(packet(base, sparse)))
        self.exact(base, candidate, single)

    def test_128_lines_and_fallback_for_129(self):
        for n in (128, 129):
            base = (b"a" + b"." * 40 + b"\n") * n
            candidate = base.replace(b"a", b"b")
            wire = sender.request(base, candidate)
            self.assertEqual(len(json.loads(wire)[1]), 128 if n == 128 else 1)
            self.assertEqual(attempt.restore(base, wire), candidate)

    def test_source_and_escaped_frame_boundaries(self):
        full = b"x" * resident.MAX_SOURCE
        self.exact(full, b"y" + full[1:], [[0, 1, "y"]])
        available = resident.MAX_FRAME - len("sha256:") - len(packet(b"", [[0, 0, ""]]))
        zeros, tail = divmod(available, 6)
        tight = b"\0" * zeros + b"x" * tail
        wire = self.exact(b"", tight, [[0, 0, tight.decode()]])
        self.assertEqual(len(wire) + 7, resident.MAX_FRAME)
        for base, new in [
            (b"", tight + b"x"), (b"\0" * resident.MAX_SOURCE, b""),
            (full, full + b"!"), (full + b"!", full), (b"same", b"same"),
            (b"", b""), (b"\xff", b""), (b"", b"\xc3"), ("abc", b"x"),
        ]:
            with self.subTest(sizes=(len(base), len(new))), self.assertRaises(ValueError):
                sender.request(base, new)

    def test_cli_no_output_on_drift_or_failed_replay(self):
        for second, replay in [(b"changed", b"new"), (b"base", b"wrong")]:
            output = io.BytesIO()
            with (
                patch.object(sys, "argv", ["sender.py", "--base", "/base"]),
                patch.object(sys, "stdin", buffer=io.BytesIO(b"new")),
                patch.object(sys, "stdout", buffer=output),
                patch.object(sys, "stderr", io.StringIO()),
                patch.object(resident, "read_base", side_effect=[b"base", second]),
                patch.object(attempt, "restore", return_value=replay) as restore,
            ):
                self.assertEqual(sender.main(), 2)
                self.assertEqual(output.getvalue(), b"")
                restore.assert_called_once_with(b"base", packet(b"base", [[0, 4, "new"]]))

    def test_cli_regular_nofollow_and_bounded_stdin(self):
        with tempfile.TemporaryDirectory() as root:
            directory = Path(root).resolve()
            base = directory / "base"
            base.write_bytes(b"abc")
            link = directory / "link"
            link.symlink_to(base)
            for path, data, code, expected in [
                (base, b"zbc", 0, packet(b"abc", [[0, 1, "z"]])),
                (base, b"abc", 2, b""),
                (base, b"\xff", 2, b""),
                (base, b"x" * (resident.MAX_SOURCE + 1), 2, b""),
                (directory, b"z", 2, b""),
                (link, b"z", 2, b""),
                ("base", b"z", 2, b""),
            ]:
                result = subprocess.run(
                    [sys.executable, "-IB", sender.__file__, "--base", path],
                    input=data, capture_output=True, timeout=10, cwd=directory,
                )
                self.assertEqual((result.returncode, result.stdout), (code, expected))
                self.assertEqual(bool(result.stderr), code != 0)
                self.assertEqual(base.read_bytes(), b"abc")
                self.assertEqual(set(directory.iterdir()), {base, link})


if __name__ == "__main__":
    unittest.main()
