"""Opt-in single-file and locked-project contract fault campaigns."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location(
    "locked_contracts_fixture", HERE.parent / "test-locked-contracts.py"
)
fixture = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(fixture)
SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
SOLVER = str(Path(sys.executable).absolute())
SOURCE = """module faults;
@id("faults.pick") fn pick(x:i64)->i64
    requires x >= 0
    ensures result == x
{ x }
@id("faults.main") fn main()->i64 ensures result == 0 { 0 }
"""


def manifest(*faults):
    return {"schema": "semaprax.contract-faults.v1", "faults": list(faults)}


def fault(name, before, after, *, target="faults.pick", equivalent=None):
    row = dict(name=name, target=target, before=before, after=after)
    if equivalent is not None:
        row["equivalent"] = equivalent
    return row


@unittest.skipUnless(
    SPX
    and Path(SPX).is_absolute()
    and TMPDIR
    and Path(TMPDIR).is_absolute()
    and importlib.util.find_spec("z3"),
    "absolute SPX and TMPDIR and local z3 required",
)
class ContractFaults(unittest.TestCase):
    def run_campaign(self, root, source, faults, code, *extra, full=True):
        path = root / "faults.json"
        path.write_text(json.dumps(faults, ensure_ascii=False))
        out = subprocess.run(
            [
                SPX,
                "verify",
                "--contracts",
                str(source),
                "--solver",
                SOLVER,
                "--scratch",
                str(root),
                "--faults",
                str(path),
                *(["--full"] if full else []),
                *map(str, extra),
            ],
            cwd=root,
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(out.returncode, code, (out.stdout, out.stderr))
        if code == 2:
            self.assertEqual(out.stdout, b"")
            return None, None
        return out.stdout, json.loads(out.stdout)

    def test_strong_weak_equivalent_invalid_and_replay(self):
        with tempfile.TemporaryDirectory(prefix="contract-faults-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "receipt.json"
            source.write_text(SOURCE)
            rejected = fault("replace_with_zero", "{ x }", "{ 0 }")
            equivalent = fault(
                "add_zero", "{ x }", "{ x + 0 }", equivalent="adding zero preserves x"
            )
            campaign = manifest(rejected, equivalent)
            raw, report = self.run_campaign(root, source, campaign, 0)
            self.assertEqual(report["status"], "proved")
            rows = {r["name"]: r["status"] for r in report["faults"]["trials"]}
            self.assertEqual(
                rows, {"replace_with_zero": "rejected", "add_zero": "equivalent"}
            )
            trial = report["faults"]["trials"][0]
            self.assertEqual(
                trial["obligation"]["replay"]["failure"]["phase"], "ensures"
            )
            self.assertTrue(trial["obligation"]["replay"]["clause"])
            self.assertTrue(trial["obligation"]["replay"]["trace"])
            receipt.write_bytes(raw)
            replay, _ = self.run_campaign(
                root, source, campaign, 0, "--replay", receipt
            )
            self.assertEqual(replay, raw)
            self.run_campaign(root, source, manifest(rejected), 2, "--replay", receipt)
            _, uncovered = self.run_campaign(
                root, source, campaign, 4, "--strict-coverage"
            )
            self.assertEqual(uncovered["status"], "incomplete")
            self.assertIn("faults.main", uncovered["faults"]["uncovered"])
            main = fault("wrong_main", "{ 0 }", "{ 1 }", target="faults.main")
            _, complete = self.run_campaign(
                root,
                source,
                manifest(rejected, main),
                0,
                "--strict-coverage",
                full=False,
            )
            self.assertEqual(complete["schema"], "semaprax.contract-fault-summary.v1")
            self.assertEqual(complete["faults"]["uncovered"], [])
            self.assertTrue(all(t["matched"] for t in complete["faults"]["trials"]))
            self.assertEqual(source.read_text(), SOURCE)

            source.write_text(
                SOURCE.replace("ensures result == x", "ensures result >= 0")
            )
            _, weak = self.run_campaign(root, source, manifest(rejected), 4)
            self.assertEqual(weak["status"], "incomplete")
            self.assertEqual(weak["faults"]["trials"][0]["status"], "survived")
            diff = weak["faults"]["trials"][0]["difference"]
            self.assertEqual(diff["before"]["value"], diff["args"][0])
            self.assertGreater(int(diff["args"][0]), 0)
            self.assertEqual(diff["after"]["value"], "0")
            self.assertNotEqual(
                diff["before"]["interpreter"], diff["after"]["interpreter"]
            )
            source.write_text(SOURCE)
            invalid = fault(
                "edit_contract", "ensures result == x", "ensures result >= 0"
            )
            _, report = self.run_campaign(root, source, manifest(invalid), 4)
            self.assertEqual(report["faults"]["trials"][0]["status"], "invalid")
            self.run_campaign(root, source, campaign, 2, "--exercise")
            self.run_campaign(root, source, manifest(rejected, rejected), 2)
            self.run_campaign(root, source, {"schema": "bad", "faults": []}, 2)
            self.run_campaign(
                root, source, manifest(fault("missing", "not present", "x")), 2
            )

    def test_contract_helper_and_arithmetic_failure_are_not_rejections(self):
        with tempfile.TemporaryDirectory(dir=TMPDIR) as work:
            root = Path(work).resolve()
            source = root / "input.spx"
            source.write_text(
                SOURCE.replace("ensures result == 0", "ensures pick(result) == 0")
            )
            _, protected = self.run_campaign(
                root, source, manifest(fault("indirect", "{ x }", "{ 0 }")), 4
            )
            self.assertEqual(
                protected["faults"]["trials"][0]["reason"], "contract_dependency"
            )
            source.write_text(SOURCE)
            _, failed = self.run_campaign(
                root, source, manifest(fault("overflow", "{ x }", "{ x + 1 }")), 4
            )
            self.assertEqual(failed["faults"]["trials"][0]["status"], "inconclusive")
            self.assertEqual(
                failed["faults"]["trials"][0]["reason"], "no_replayed_clause"
            )

    def test_locked_provider_fault_and_lock_drift(self):
        with tempfile.TemporaryDirectory(prefix="project-faults-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            fixture.fixture(root)
            project = root / "semaprax.toml"
            exported = subprocess.run(
                [SPX, "verify", "--contract-source", str(project)],
                cwd=root,
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(exported.returncode, 0, (exported.stdout, exported.stderr))
            canonical = json.loads(exported.stdout)["source"]
            before = "{\n    x\n}"
            self.assertEqual(canonical.count(before), 1)
            campaign = manifest(
                fault("bad_provider", before, "{\n    0\n}", target="vendor.math.step")
            )
            raw, report = self.run_campaign(root, project, campaign, 0)
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["faults"]["trials"][0]["status"], "rejected")
            receipt = root / "project-receipt.json"
            trial = report["faults"]["trials"][0]
            self.assertEqual(
                trial["obligation"]["replay"]["failure"]["phase"], "ensures"
            )
            self.assertTrue(trial["obligation"]["replay"]["clause"])
            self.assertTrue(trial["obligation"]["replay"]["trace"])
            receipt.write_bytes(raw)
            replay, _ = self.run_campaign(
                root, project, campaign, 0, "--replay", receipt
            )
            self.assertEqual(replay, raw)
            lock = root / "semaprax.lock"
            lock.write_bytes(b"{}")
            self.run_campaign(root, project, campaign, 2)


if __name__ == "__main__":
    unittest.main()
