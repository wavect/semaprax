"""Receipt, snapshot and selected-index controls for checked triage."""

import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import triage  # noqa: E402

GOOD = 'module demo;\n@id("app.main") fn main() -> i64 { 0 }\n'
WARNING = "module demo;\nfn helper() -> i64 { 7 }\n" + GOOD.split("\n", 1)[1]
BAD = GOOD.replace("0", "missing + wrong")


def request(sources):
    return json.dumps(
        [s.decode() for s in sources], ensure_ascii=False, separators=(",", ":")
    ).encode()


def receipt(wire, runs):
    data = dict(
        schema="semaprax.check-triage.v1",
        request="sha256:" + hashlib.sha256(wire).hexdigest(),
        runs=runs,
    )
    return json.dumps(data, separators=(",", ":")).encode() + b"\n"


class Triage(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.args = [
            "--compiler",
            str(Path(sys.executable).resolve()),
            "--scratch",
            str(self.root),
        ]

    def source(self, name, text):
        path = self.root / name
        path.write_text(text, encoding="utf-8")
        return str(path)

    def cli(self, *args):
        return subprocess.run(
            [sys.executable, "-I", "-S", "-B", triage.__file__, *self.args, *args],
            capture_output=True,
            env={},
            timeout=45,
        )

    def test_child_setup_refusal_is_atomic(self):
        path = self.source("ok.spx", GOOD)
        with (
            patch.object(sys, "argv", ["triage.py", *self.args, path]),
            patch.object(
                triage.resident,
                "invoke",
                side_effect=subprocess.SubprocessError("private setup"),
            ),
            patch.object(sys, "stderr", io.StringIO()) as err,
            patch.object(sys, "stdout", io.StringIO()) as out,
        ):
            self.assertEqual(triage.main(), 2)
            self.assertEqual(out.getvalue(), "")
            self.assertEqual(err.getvalue(), "input-or-compiler-refused\n")

    def test_runs_preserve_indices_and_validate_each_source(self):
        sources = [b"a", b"a", b"x", b"y", b"z"]
        wire = request(sources)
        runs = [[2], [2, 1, 1, "SPX-T103", [0, 1]], [1, 0, 1, "SPX-W002", None]]
        rows = triage.expand(receipt(wire, runs), 1, wire, sources)
        self.assertEqual(
            rows,
            [triage.CLEAN] * 2
            + [(1, 1, "SPX-T103", [0, 1])] * 2
            + [(0, 1, "SPX-W002", None)],
        )
        for last in ("é".encode(), b""):
            mixed = [b"ab", last]
            wire = request(mixed)
            with self.assertRaises(ValueError):
                triage.expand(
                    receipt(wire, [[2, 1, 0, "SPX-T103", [0, 1]]]), 1, wire, mixed
                )

    def test_malformed_runs(self):
        sources = [b"a"] * 2
        wire = request(sources)
        for runs in [
            [],
            [[True], [1]],
            [[2, False, 1, "SPX-T103", None]],
            [[1], [1]],
            [[1]],
            [[3]],
            [[0], [2]],
            [[2, -1, 1, "SPX-T103", None]],
            [[2, 0, 0, "SPX-T103", None]],
            [[2, 2**64, 1, "SPX-T103", None]],
            [[2, 1, 0, "SPX-T103"]],
            [[2, 1, 0, "SPX-T103", [False, 1]]],
            [[2, 1, 0, "SPX-T103", [1, 0]]],
            [[2, 1, 0, "SPX-T103", [0, 2]]],
            [[2, 1, 0, "SPX-foo\n", None]],
            [[1, 1, 0, "SPX-T103", None]] * 2,
        ]:
            with self.subTest(runs=runs), self.assertRaises(ValueError):
                triage.expand(receipt(wire, runs), 1, wire, sources)

    def test_binding_framing_and_status(self):
        sources = [b"a"]
        wire = request(sources)
        good = receipt(wire, [[1]])
        for malformed in (
            good + good,
            good[:-1],
            good.replace(b"v1", b"v2"),
            good.replace(b'"runs":', b'"runs":[],"runs":'),
            good.replace(b'"runs":', b'"extra":1,"runs":'),
            b"{}\n",
            b"[]\n",
            b"\xff\n",
        ):
            with self.assertRaises(ValueError):
                triage.expand(malformed, 0, wire, sources)
        with self.assertRaisesRegex(ValueError, "request-mismatch"):
            triage.expand(good, 0, b" " + wire, sources)
        with self.assertRaisesRegex(ValueError, "status-mismatch"):
            triage.expand(good, 1, wire, sources)

    def test_focus_rechecks_all_counts_and_prefers_first_error(self):
        brief = [
            1,
            ["warning", "SPX-W004", None, "warning"],
            ["error", "SPX-T103", [0, 2], "message\nline"],
            ["error", "SPX-T103", None, "again"],
        ]
        raw = json.dumps(brief).encode() + b"\n"
        source = "é".encode()
        expected = (2, 1, "SPX-T103", [0, 2])
        text = triage.detail(raw, 1, source, expected)
        self.assertEqual(json.loads(text), brief)
        self.assertNotIn("\n", text)
        for mutation in [
            (1, 1, "SPX-T103", [0, 2]),
            (2, 1, "SPX-T103", None),
            (2, 1, "SPX-W004", None),
        ]:
            with self.assertRaisesRegex(ValueError, "focus-mismatch"):
                triage.detail(raw, 1, source, mutation)
        for altered in (
            raw.replace(b"[0, 2]", b"[1, 2]"),
            raw.replace(b'"warning",', b'"other",'),
            raw.replace(b'"again"', b"false"),
            raw.replace(b"[1,", b"[true,"),
        ):
            with self.assertRaises(ValueError):
                triage.detail(altered, 1, source, expected)
        with self.assertRaises(ValueError):
            triage.detail(raw, 0, source, expected)

    def test_budget_and_stale_nonselected_file(self):
        one = self.source("secret", "first")
        two = self.source("fixture", "second")
        wire = request([b"first", b"second"])
        answer = (0, receipt(wire, [[2]]))
        with patch.object(triage.resident, "invoke", return_value=answer) as compiler:
            status, out = triage.run([*self.args, one, two])
            self.assertEqual(status, 0)
            self.assertEqual(compiler.call_args.args[1], wire)
            self.assertNotIn(b"secret", out)
            self.assertEqual(
                triage.run([*self.args, "--max-bytes", str(len(out)), one, two]),
                (0, out),
            )
            with self.assertRaisesRegex(ValueError, "budget-exceeded"):
                triage.run([*self.args, "--max-bytes", str(len(out) - 1), one, two])

        def edit(argv, data, *_):
            if argv[-1] == "--triage-json":
                return answer
            self.assertEqual((argv[-1], data), ("--brief-json", b"second"))
            Path(one).write_bytes(b"changed")
            return 0, b"[0]\n"

        with patch.object(triage.resident, "invoke", side_effect=edit):
            with self.assertRaisesRegex(ValueError, "source-drift"):
                triage.run([*self.args, "--focus", "1", one, two])

    def test_refuse_ambiguous_indices_and_unbounded_paths_before_spawn(self):
        path = self.source("fixture", "valid")
        symlink = self.root / "link"
        symlink.symlink_to(path)
        fifo = self.root / "fifo"
        os.mkfifo(fifo)
        empty = self.source("large", " " * (262144 + 1))
        escaped = self.source("escaped", "\0" * 262144)
        broken = self.source("broken", "")
        Path(broken).write_bytes(b"\xff")
        with patch.object(triage.resident, "invoke") as compiler:
            for args in (
                [],
                [path] * 33,
                ["--focus", "01", path],
                ["--focus", "1", path],
                ["--focus", "0", "--focus", "0", path],
                ["--max-bytes", "0", path],
                ["--bad", path],
                [str(self.root)],
                [str(symlink)],
                [str(fifo)],
                [empty],
                [broken],
                [escaped],
            ):
                with self.subTest(args=args), self.assertRaises(ValueError):
                    triage.run([*self.args, *args])
            compiler.assert_not_called()
        result = self.cli(str(symlink))
        self.assertEqual(
            (result.returncode, result.stdout, result.stderr),
            (2, b"", b"input-or-compiler-refused\n"),
        )

    @unittest.skipUnless(os.environ.get("SPX"), "set SPX for live compiler coverage")
    def test_live_duplicates_clean_warning_and_failure(self):
        self.args[1] = str(Path(os.environ["SPX"]).resolve(strict=True))
        good = self.source("good.spx", GOOD)
        warning = self.source("warning.spx", WARNING)
        bad = self.source("bad.spx", BAD)
        paths = [good, warning, bad, bad, good]
        batch = self.cli(*paths)
        self.assertEqual((batch.returncode, batch.stderr), (1, b""))
        lines = batch.stdout.decode().splitlines()
        self.assertEqual([x.split()[0] for x in lines], ["5", "1", "2", "3"])
        self.assertEqual(lines[1].split()[1], "0")
        self.assertGreater(int(lines[1].split()[2]), 0)
        self.assertEqual(lines[2][1:], lines[3][1:])
        self.assertNotIn(str(self.root), batch.stdout.decode())
        self.assertEqual(self.cli(*paths).stdout, batch.stdout)
        for i in (0, 1, 3):
            selected = self.cli("--focus", str(i), *paths)
            self.assertEqual((selected.returncode, selected.stderr), (1, b""))
            heading, summary, detail = selected.stdout.decode().splitlines()
            self.assertEqual(heading, lines[0])
            self.assertEqual(summary, lines[i] if i else "0 clean")
            self.assertTrue(detail.startswith(f"detail {i} "))
            brief = subprocess.run(
                [self.args[1], "check", "--brief-json"],
                input=Path(paths[i]).read_bytes(),
                cwd=self.root,
                capture_output=True,
                timeout=30,
                env={},
            )
            self.assertEqual(
                json.loads(detail.split(" ", 2)[2]), json.loads(brief.stdout)
            )
        self.assertEqual(self.cli(good, warning).returncode, 0)
        refused = self.cli("--max-bytes", "1", *paths)
        self.assertEqual(
            (refused.returncode, refused.stdout, refused.stderr),
            (2, b"", b"budget-exceeded\n"),
        )
