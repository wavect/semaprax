import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import resident


def wire(base, *rounds):
    return json.dumps([resident.digest(base), *rounds], ensure_ascii=True).encode()


class PrepareTests(unittest.TestCase):
    def test_utf8_adjacent_edits_and_prior_digest(self):
        base = "aébc".encode()
        sources, frames = resident.prepare(
            base, wire(base, [[1, 3, "Z"], [3, 4, "!"]], [[0, 1, "A"]])
        )
        self.assertEqual(sources, [base, b"aZ!c", b"AZ!c"])
        self.assertEqual(json.loads(frames[0]), ["aébc"])
        self.assertEqual(
            json.loads(frames[2]), [resident.digest(b"aZ!c"), [[0, 1, "A"]]]
        )
        self.assertTrue(all(x.endswith(b"\n") and x.count(b"\n") == 1 for x in frames))

    def test_refuses_bad_edits_and_envelopes(self):
        base = "éxy".encode()
        for edits in (
            [[1, 2, "x"]],
            [[0, 3, "x"], [2, 4, "y"]],
            [[0, 0, "x"], [0, 0, "y"]],
            [[True, 1, "x"]],
            [[0, 99, "x"]],
            [],
            [[0, 0, 3]],
            [[0, 0, "\ud800"]],
        ):
            with (
                self.subTest(edits=edits),
                self.assertRaises((ValueError, UnicodeError)),
            ):
                resident.prepare(base, wire(base, edits))
        for raw in (b"[]", b"[NaN,[]]", b"[1,[]]", b'["bad",[]]', b"\xff"):
            with self.subTest(raw=raw), self.assertRaises((ValueError, UnicodeError)):
                resident.prepare(base, raw)
        with self.assertRaises(ValueError):
            resident.prepare(base, wire(base, *([[[0, 0, ""]]] * 64)))


class RunTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name).resolve()
        self.compiler = self.root / "compiler"
        self.compiler.write_bytes(b"mock")
        self.base = self.root / "base.spx"
        self.base.write_bytes(b"abc")
        self.raw = wire(b"abc", [[1, 2, "x"]])

    def test_brief_exact_output_and_status(self):
        reply = b'[0]\n[1,["error","E",null,"message"]]\n'
        with patch.object(resident, "invoke", return_value=(1, reply)) as invoke:
            self.assertEqual(
                resident.run(self.compiler, self.base, self.root, self.raw, False),
                (1, reply),
            )
        argv, frames, _, _ = invoke.call_args.args
        self.assertEqual(argv[1:], ["check", "--edits-json", "--multi"])
        self.assertEqual(json.loads(frames.splitlines()[1])[0], resident.digest(b"abc"))

    def test_summary_unicode_edits_recovery_and_exact_status(self):
        raw = wire(b"abc", [[0, 3, "é"]], [[0, 2, ""]])
        reply = b'[0,1,"SPX-W101",[2,3]]\n[2,1,"SPX-T203",[0,2]]\n[]\n'
        with patch.object(resident, "invoke", return_value=(1, reply)) as invoke:
            self.assertEqual(
                resident.run(self.compiler, self.base, self.root, raw, summary=True),
                (1, reply),
            )
        self.assertEqual(
            invoke.call_args.args[0][1:], ["check", "--edits-json", "--multi", "--summary"]
        )
        warnings = b'[0,2,"SPX-WA103",null]\n' * 2
        with patch.object(resident, "invoke", return_value=(0, warnings)):
            self.assertEqual(
                resident.run_supplied(self.compiler, b"abc", self.root, self.raw, False, True),
                (0, warnings),
            )

    def test_summary_rejects_bad_counts_codes_spans_and_frames(self):
        raw = wire(b"abc", [[0, 3, "é"]])
        for row in (
            {}, [0], [1, 0, "SPX-T203"], [1, 0, "SPX-T203", None, 1],
            [True, 0, "SPX-T203", None], [1, False, "SPX-T203", None],
            [1.0, 0, "SPX-T203", None], [0, 0, "SPX-T203", None],
            [-1, 2, "SPX-T203", None], [2, -1, "SPX-T203", None],
            *([1, 0, code, None] for code in (None, "E", "SPX-T20", "SPX-T20٣", "SPX-t203")),
            *([1, 0, "SPX-T203", span] for span in (
                {}, [1], [True, 2], [-1, 0], [2, 0], [0, 3], [0, 1], [1, 2],
            )),
        ):
            with self.subTest(row=row), self.assertRaises(ValueError):
                resident.summary_line(resident.encode(row), "é".encode())
        self.assertEqual(resident.summary_line(b'[1,0,"SPX-P105",[2,2]]', "é".encode()), 1)
        for status, response in (
            (1, b'[]\n[1,0,"SPX-T203",[0,3]]\n'),
            (1, b'[]\n[1,0,"SPX-T203",[0,1]]\n'),
            (0, b'[1,0,"SPX-T203",null]\n[]\n'),
            (1, b'[]\n[0,2,"SPX-W101",null]\n'),
            (2, b"[]\n[]\n"),
            (0, b"[]\n"),
            (0, b"[]\n[]"),
        ):
            with (
                self.subTest(response=response),
                patch.object(resident, "invoke", return_value=(status, response)),
                self.assertRaises(ValueError),
            ):
                resident.run(self.compiler, self.base, self.root, raw, summary=True)

    def test_summary_and_full_are_mutually_exclusive(self):
        with patch.object(resident, "invoke") as invoke:
            with self.assertRaisesRegex(ValueError, "mutually exclusive"):
                resident.run(self.compiler, self.base, self.root, self.raw, True, summary=True)
            invoke.assert_not_called()

    def test_full_each_source_and_exact_output(self):
        def item(source, status):
            rows = (
                [{"severity": "error"}]
                if status
                else [
                    {
                        "status": "verified",
                        "path": "probe.spx",
                        "revision": resident.digest(b"revision"),
                    }
                ]
            )
            return resident.encode(
                {
                    "schema": "semaprax.check-batch.v1",
                    "items": [
                        {
                            "index": 0,
                            "source": resident.digest(source),
                            "exit": status,
                            "rows": rows,
                        }
                    ],
                }
            )

        data = item(b"abc", 0) + item(b"axc", 1)
        with patch.object(resident, "invoke", return_value=(1, data)) as invoke:
            self.assertEqual(
                resident.run(self.compiler, self.base, self.root, self.raw, True),
                (1, data),
            )
        self.assertEqual(
            invoke.call_args.args[0][1:], ["check", "--edits-json", "--multi", "--full"]
        )
        bad = data.replace(b'"index":0', b'"index":true', 1)
        with (
            patch.object(resident, "invoke", return_value=(1, bad)),
            self.assertRaises(ValueError),
        ):
            resident.run(self.compiler, self.base, self.root, self.raw, True)
        bad = data.replace(b'"severity":"error"', b'"severity":"warning"')
        with (
            patch.object(resident, "invoke", return_value=(1, bad)),
            self.assertRaises(ValueError),
        ):
            resident.run(self.compiler, self.base, self.root, self.raw, True)

    def test_refuses_partial_malformed_status_and_drift(self):
        for status, response in (
            (0, b"[0]\n"),
            (0, b"[0]\n[1]\n"),
            (2, b"[0]\n[0]\n"),
            (0, b"[0]\n[0]"),
            (0, b"[0]\n[true]\n"),
        ):
            with (
                self.subTest(response=response),
                patch.object(resident, "invoke", return_value=(status, response)),
            ):
                with self.assertRaises(ValueError):
                    resident.run(self.compiler, self.base, self.root, self.raw, False)

        def changed(*args):
            self.base.write_bytes(b"changed")
            return 0, b"[0]\n[0]\n"

        with (
            patch.object(resident, "invoke", side_effect=changed),
            self.assertRaisesRegex(ValueError, "base changed"),
        ):
            resident.run(self.compiler, self.base, self.root, self.raw, False)

    def test_rejects_nonregular_and_relative_paths(self):
        link = self.root / "link"
        link.symlink_to(self.base)
        for path in (link, self.root, Path("relative")):
            with self.subTest(path=path), self.assertRaises(ValueError):
                resident.run(self.compiler, path, self.root, self.raw, False)


if __name__ == "__main__":
    unittest.main()
