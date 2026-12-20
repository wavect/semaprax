"""Live repair comparison, revealing later diagnostics and stale replay."""

import json
import os
from unittest.mock import patch
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import repair_check as rc

SPX = os.environ.get("SPX")


@unittest.skipUnless(SPX, "set SPX to a trusted absolute compiler")
class RepairCheckLive(unittest.TestCase):
    def test_revealed_failure_and_replay(self):
        before = (
            b'module demo;\n# comment\n@id("app.main") fn main() -> i64 { false }\n'
        )
        after = before.replace(b"# comment", b"// comment")
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            a, b, receipt = root / "a.spx", root / "b.spx", root / "receipt.json"
            a.write_bytes(before)
            b.write_bytes(after)
            cmd = [
                sys.executable,
                str(Path(rc.__file__)),
                "--compiler",
                SPX,
                "--before",
                str(a),
                "--after",
                str(b),
            ]
            first = subprocess.run(cmd, capture_output=True, timeout=120)
            self.assertEqual(first.returncode, 0, first.stderr)
            doc = json.loads(first.stdout)
            self.assertIn("SPX-P001", doc["cleared"])
            self.assertEqual(doc["after"]["status"], "rejected")
            self.assertTrue(doc["new"])
            receipt.write_bytes(first.stdout)
            self.assertEqual(
                subprocess.run(
                    cmd + ["--verify", str(receipt)], capture_output=True, timeout=120
                ).stdout,
                first.stdout,
            )
            b.write_bytes(after + b"\n")
            stale = subprocess.run(
                cmd + ["--verify", str(receipt)], capture_output=True, timeout=120
            )
            self.assertNotEqual(stale.returncode, 0)
            self.assertEqual(stale.stdout, b"")
            self.assertEqual(a.read_bytes(), before)

    def test_success_and_persisting(self):
        before = b'module demo;\n# comment\n@id("app.main") fn main() -> i64 { 0 }\n'
        fixed = before.replace(b"# comment", b"// comment")
        good = rc.compare(Path(SPX), before, fixed)
        self.assertIn("SPX-P001", good["cleared"])
        self.assertEqual(good["after"]["status"], "valid")
        same = rc.compare(Path(SPX), before, before)
        self.assertIn("SPX-P001", same["persisting"])
        self.assertEqual(same["after"]["status"], "rejected")

    def test_invalid_input_refused(self):
        with self.assertRaises((ValueError, UnicodeError)):
            rc.check(Path(SPX), b"\xff")
        with self.assertRaises(ValueError):
            rc.check(Path(SPX), b"x" * (rc.LIMIT + 1))

    def test_require_cleared(self):
        with tempfile.TemporaryDirectory() as d:
            a, b, receipt = [Path(d) / n for n in ("before", "after", "receipt")]
            before = (
                b'module demo;\n# comment\n@id("app.main") fn main() -> i64 { 0 }\n'
            )
            good = before.replace(b"#", b"//")
            a.write_bytes(before)

            def run(target="SPX-P001", verify=False):
                cmd = [
                    sys.executable,
                    "-I",
                    "-B",
                    rc.__file__,
                    "--compiler",
                    SPX,
                    "--before",
                    a,
                    "--after",
                    b,
                    "--require-cleared",
                    target,
                ]
                if verify:
                    cmd += ["--verify", receipt]
                return subprocess.run(cmd, capture_output=True, timeout=120)

            for candidate, code, decision in [
                (before, 3, "invalid"),
                (good.replace(b" 0 ", b" false "), 3, "invalid"),
                (good, 0, "cleared"),
            ]:
                b.write_bytes(candidate)
                result = run()
                self.assertEqual(result.returncode, code, result.stderr)
                doc = json.loads(result.stdout)
                self.assertEqual(
                    (doc["target"], doc["decision"]), ("SPX-P001", decision)
                )
                receipt.write_bytes(result.stdout)
                replay = run(verify=True)
                self.assertEqual(
                    (replay.returncode, replay.stdout), (code, result.stdout)
                )
            absent = run("SPX-T215")
            self.assertEqual(
                (absent.returncode, json.loads(absent.stdout)["decision"]),
                (4, "absent"),
            )
            for refusal in (run("SPX-T215", True), run("invalid")):
                self.assertEqual((refusal.returncode, refusal.stdout), (1, b""))
            doc["decision"] = "absent"
            receipt.write_bytes(rc.review.encode(doc))
            tampered = run(verify=True)
            self.assertEqual((tampered.returncode, tampered.stdout), (1, b""))
            self.assertEqual(a.read_bytes(), before)
            self.assertEqual(b.read_bytes(), good)


class ProjectionControls(unittest.TestCase):
    def test_invalid_span_or_status(self):
        for status, severity, start, end in [
            ("rejected", "error", 1, 2),
            ("rejected", "error", 0, 1),
            ("rejected", "error", True, 2),
            ("rejected", "error", 2, 3),
            ("valid", "error", 0, 2),
            ("rejected", "warning", 0, 2),
            ("valid", "other", 0, 2),
        ]:
            p = {
                "status": status,
                "diagnostics": [
                    dict(code="SPX-P001", severity=severity, start=start, end=end)
                ],
            }
            with (
                patch.object(rc, "invoke", return_value=p),
                self.assertRaises(ValueError),
            ):
                rc.check(None, "π".encode())

    def test_wire_limits_and_duplicate_fields(self):
        def send(*args, stdout, **kwargs):
            stdout.write(wire)
            return subprocess.CompletedProcess(args, 0)

        for wire, reason in [
            (b'{"a":{"b":1,"b":1}}', "duplicate compiler field"),
            (b"x" * 65, "compiler refused"),
        ]:
            with (
                patch.object(rc, "OUTPUT", 64),
                patch.object(rc.subprocess, "run", side_effect=send),
                self.assertRaisesRegex(ValueError, reason),
            ):
                rc.invoke("compiler", b"x", "check")
