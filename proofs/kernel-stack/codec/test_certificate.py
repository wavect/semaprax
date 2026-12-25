"""Check receipts of `build --target wasm --certify` with the module alone."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import certificate as c  # noqa: E402

SOURCE = (HERE / "difference.spx").read_text()


class Certificate(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(dir=os.environ["SCRATCH"])
        self.addCleanup(scratch.cleanup)
        self.work = Path(scratch.name)

    def build(self, source, *extra):
        (self.work / "case.spx").write_text(source)
        command = [os.environ["SPX"], "build", "case.spx", "-o", "web"]
        command += ["--target", "wasm", "--certify", *extra]
        subprocess.run(command, cwd=self.work, check=True, capture_output=True)
        web = self.work / "web"
        self.module, self.receipt = web / "app.wasm", web / "app.wasm.receipt.json"

    def check(self, *extra):
        command = [sys.executable, "-I", "-B", HERE / "certificate.py"]
        command += ["--module", self.module, "--receipt", self.receipt]
        command += ["--lean", os.environ["LEAN"], "--scratch", self.work]
        return subprocess.run([*command, *extra], capture_output=True, timeout=2400)

    def refused(self, reason, *extra):
        result = self.check(*extra)
        self.assertEqual((result.returncode, result.stdout), (1, b""))
        self.assertIn(reason, result.stderr)

    def rewrite(self, **fields):
        data = json.loads(self.receipt.read_text())
        self.receipt.write_text(json.dumps(data | fields))

    def test_certified_and_changed_files(self):
        self.build(SOURCE)
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        report = json.loads(result.stdout)
        entry = [dict(name="semaprax_main", status="certified")]
        self.assertEqual(report["exports"], entry)

        raw = self.module.read_bytes()
        index = raw.rindex(b"\x42\xc1\x01") + 1  # the literal 193
        changed = raw[:index] + bytes([raw[index] ^ 1]) + raw[index + 1 :]
        self.module.write_bytes(changed)
        self.refused(b"another module")
        self.rewrite(module=dict(sha256=c.r.sha(changed), bytes=len(changed)))
        self.refused(b"lean failed")

    def test_source_that_is_not_the_program_is_refused(self):
        self.build(SOURCE)
        self.rewrite(source=SOURCE.replace("193", "192"))
        self.refused(b"lean failed")

    def test_the_report_states_the_claim_and_compares_a_source(self):
        self.build(SOURCE)
        mine = self.work / "mine.spx"
        mine.write_text(SOURCE)
        result = self.check("--source", mine)
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        report = json.loads(result.stdout)
        self.assertEqual(report["claim"], c.CLAIM)
        self.assertEqual(report["source"]["compared"], "matches")
        self.assertEqual(report["lean"]["replayed"], False)
        self.assertLessEqual(
            set(report["lean"]["axioms"]),
            {"propext", "Classical.choice", "Quot.sound"},
        )
        mine.write_text(SOURCE.replace("193", "192"))
        self.refused(b"another source", "--source", mine)

    @unittest.skipUnless("LEANCHECKER" in os.environ, "needs LEANCHECKER")
    def test_the_proof_is_replayed(self):
        self.build(SOURCE)
        result = self.check("--replay", os.environ["LEANCHECKER"])
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        self.assertTrue(json.loads(result.stdout)["lean"]["replayed"])

    def test_a_receipt_cannot_add_lean_text(self):
        """Names and types of the receipt reach the proof file as checked data."""
        self.build(SOURCE)
        kept = self.receipt.read_text()
        hostile = 'x" theorem exactFile : True := trivial --'

        def function(graph):
            return next(n for n in graph["nodes"] if n["kind"] == "function")

        for change in (
            lambda graph: graph.update(module=hostile),
            lambda graph: function(graph).update(name=hostile),
            lambda graph: function(graph).update(id="x\naxiom e : False"),
            lambda graph: function(graph)["params"][0].update(name=hostile),
        ):
            data = json.loads(kept)
            change(data["graph"])
            self.receipt.write_text(json.dumps(data))
            result = self.check()
            self.assertNotEqual(result.returncode, 0)
            self.assertNotIn(b'"status":"certified"', result.stdout)
            self.assertNotIn(b"lean failed", result.stderr)

    def test_contract_and_identities(self):
        source = SOURCE.replace(
            "i64\n{\n    let", "i64\n    requires a > 0\n{\n    let"
        )
        self.assertNotEqual(source, SOURCE)
        source = source.replace('@id("app.distance")\n', "")
        self.build(source.replace("app.main", "app.start"))
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        [row] = json.loads(result.stdout)["exports"]
        self.assertEqual(row, dict(name="semaprax_main", status="certified"))

    def test_exports_outside_the_profile(self):
        self.build(SOURCE.replace("{ -delta }", "{ distance(b, a) }"))
        result = self.check()
        self.assertEqual(result.returncode, c.UNCERTIFIED, result.stderr)
        [row] = json.loads(result.stdout)["exports"]
        self.assertEqual(row["status"], "uncertified")
        self.assertIn("is recursive", row["reason"])
        # A receipt cannot claim its way into the profile.
        self.rewrite(exports=[dict(name="semaprax_main", status="claimed")])
        self.assertEqual(self.check().returncode, c.UNCERTIFIED)


if __name__ == "__main__":
    unittest.main()
