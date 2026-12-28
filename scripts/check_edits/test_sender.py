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

    def test_session_sparse_unicode_and_return_to_base(self):
        middle = b"\r\n" + b"x" * 60 + b"\n"
        base = b"a" + middle + b"b"
        first = "🙂".encode() + middle + b"c"
        versions = [first, first + b"\0", base]
        raw = sender.session(base, versions)
        self.assertEqual(raw, resident.encode([
            resident.digest(base),
            [[0, 1, "🙂"], [len(base) - 1, len(base), "c"]],
            [[len(first), len(first), "\0"]],
            [[0, 4, "a"], [len(first) - 1, len(first) + 1, "b"]],
        ]))
        sources, frames = resident.prepare(base, raw)
        self.assertEqual(sources, [base, *versions])
        for before, after, frame in zip(sources[:-1], versions, frames[1:], strict=True):
            _, edits = json.loads(sender.request(before, after))
            self.assertEqual(frame, resident.encode([resident.digest(before), edits]))

    def test_session_limits_and_invalid_versions(self):
        versions = [str(n).encode() for n in range(63)]
        raw = sender.session(b"", versions)
        self.assertEqual(resident.prepare(b"", raw)[0], [b"", *versions])
        for bad in ([], versions + [b"x"], [b""], [b"x", b"x"], [b"x", "y"],
                    [b"\xff"], [b"x" * (resident.MAX_SOURCE + 1)], (b"x",)):
            with self.subTest(count=len(bad)), self.assertRaises(ValueError):
                sender.session(b"", bad)
        # Each pair fits individually. The third source or wire frame
        # makes the combined session too large.
        with patch.object(resident, "MAX_INPUT", 200):
            with self.assertRaisesRegex(ValueError, "cumulative source limit"):
                sender.session(b"a" * 80, [b"b" * 80, b"c" * 80])
            with self.assertRaisesRegex(ValueError, "frame budget"):
                sender.session(b"", [b"\0" * 10, b""])

    def test_session_rejects_stale_round_and_intermediate_replay_drift(self):
        with patch.object(sender, "request", return_value=packet(b"x", [[0, 1, "z"]])):
            with self.assertRaisesRegex(ValueError, "stale round"):
                sender.session(b"a", [b"z"])
        original = resident.prepare

        def changed(base, raw):
            sources, frames = original(base, raw)
            if len(sources) == 3:
                sources[1] = b"wrong"
            return sources, frames

        with patch.object(resident, "prepare", side_effect=changed):
            with self.assertRaisesRegex(ValueError, "session replay mismatch"):
                sender.session(b"a", [b"b", b"c"])

    def test_session_cli_all_or_nothing(self):
        expected = resident.encode([resident.digest(b"a"), [[0, 1, "é"]], [[0, 2, ""]]])
        good = '["é",""]'.encode()
        with patch.object(resident, "MAX_INPUT", 256):
            for raw, second, result in [
                (good, b"a", expected), (good, b"changed", b""),
                (b'["b","b"]', b"a", b""), (b'["b",false]', b"a", b""),
                (b'"b"', b"a", b""), (b'["b",[]]', b"a", b""),
                (b'["\\ud800"]', b"a", b""), (b"\xff", b"a", b""),
                (good + b" " * 256, b"a", b""),
            ]:
                output = io.BytesIO()
                with (
                    self.subTest(raw=raw, second=second),
                    patch.object(sys, "argv", ["sender.py", "--base", "/base", "--session"]),
                    patch.object(sys, "stdin", buffer=io.BytesIO(raw)),
                    patch.object(sys, "stdout", buffer=output),
                    patch.object(sys, "stderr", io.StringIO()),
                    patch.object(resident, "read_base", side_effect=[b"a", second]),
                ):
                    self.assertEqual(sender.main(), 0 if result else 2)
                    self.assertEqual(output.getvalue(), result)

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
