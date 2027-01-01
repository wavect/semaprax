"""Opt-in per-instance generic fault coverage, including locked dependencies."""

import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

import test_contract_faults as helpers

SOURCE = """module generic_faults;
@id("generic.choose") fn choose<T>(a:T,b:T,c:T)->T
    ensures result == a
{ a }
@id("generic.main") fn main()->i64 ensures result == 1 {
    let number = choose<i64>(1,2,3);
    let flag = choose<bool>(true,false,true);
    if flag { number } else { 0 }
}
"""
PROVIDER = """module vendor.math;
@id("vendor.math.choose") fn choose<T>(a:T,b:T,c:T)->T
    ensures result == a
{ a }
@id("vendor.math.main") fn main()->i64 ensures result == 0 { 0 }
"""
APP = """module consumer.app;
use function @id("vendor.math.choose") from vendor.math as pick;
@id("consumer.main") fn main()->i64 ensures result == 1 {
    let number = pick<i64>(1,2,3);
    let flag = pick<bool>(true,false,true);
    if flag { number } else { 0 }
}
"""


@unittest.skipUnless(
    helpers.SPX
    and Path(helpers.SPX).is_absolute()
    and helpers.TMPDIR
    and Path(helpers.TMPDIR).is_absolute()
    and importlib.util.find_spec("z3"),
    "absolute SPX and TMPDIR plus z3 required",
)
class GenericFaults(unittest.TestCase):
    def run_campaign(self, root, source, campaign, code, *extra):
        path = root / "faults.json"
        path.write_text(json.dumps(campaign))
        result = subprocess.run(
            [
                helpers.SPX,
                "verify",
                "--contracts",
                str(source),
                "--solver",
                helpers.SOLVER,
                "--scratch",
                str(root),
                "--faults",
                str(path),
                "--full",
                *map(str, extra),
            ],
            cwd=root,
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(result.returncode, code, (result.stdout, result.stderr))
        if code == 2:
            self.assertEqual(result.stdout, b"")
            return None, None
        return result.stdout, json.loads(result.stdout)

    def test_generic_mixed_equivalence_coverage_and_contract_edit(self):
        with tempfile.TemporaryDirectory(
            prefix="generic-faults-", dir=helpers.TMPDIR
        ) as work:
            root = Path(work).resolve()
            source = root / "input.spx"
            source.write_text(SOURCE)
            mixed = helpers.fault(
                "three_distinct",
                "{ a }",
                "{ if a != b && b != c && a != c { b } else { a } }",
                target="generic.choose",
            )
            _, report = self.run_campaign(root, source, helpers.manifest(mixed), 4)
            self.assertEqual(report["status"], "incomplete")
            trial = report["faults"]["trials"][0]
            instances = {
                tuple(row["type_arguments"]): row for row in trial["instances"]
            }
            self.assertEqual(set(instances), {("i64",), ("bool",)})
            self.assertEqual(instances[("i64",)]["status"], "rejected")
            self.assertEqual(instances[("bool",)]["status"], "equivalent")
            self.assertIn(instances[("bool",)]["id"], report["faults"]["uncovered"])
            self.assertNotIn(instances[("i64",)]["id"], report["faults"]["uncovered"])

            plain = helpers.fault(
                "return_second", "{ a }", "{ b }", target="generic.choose"
            )
            raw, rejected = self.run_campaign(root, source, helpers.manifest(plain), 0)
            self.assertEqual(
                {row["status"] for row in rejected["faults"]["trials"][0]["instances"]},
                {"rejected"},
            )
            receipt = root / "receipt.json"
            receipt.write_bytes(raw)
            replay, _ = self.run_campaign(
                root, source, helpers.manifest(plain), 0, "--replay", receipt
            )
            self.assertEqual(replay, raw)
            altered = helpers.fault(
                "change_contract",
                "ensures result == a",
                "ensures result == b",
                target="generic.choose",
            )
            _, invalid = self.run_campaign(root, source, helpers.manifest(altered), 4)
            self.assertEqual(invalid["faults"]["trials"][0]["status"], "invalid")

    def test_surviving_change_replays_each_concrete_return(self):
        with tempfile.TemporaryDirectory(dir=helpers.TMPDIR) as tmp:
            root = Path(tmp).resolve()
            source = root / "input.spx"
            source.write_text(
                SOURCE.replace(
                    "ensures result == a", "ensures result == a || result == b"
                )
                .replace("choose<i64>(1,2,3)", "choose<i64>(1,1,3)")
                .replace(
                    "choose<bool>(true,false,true)", "choose<bool>(true,true,true)"
                )
            )
            case = helpers.fault("other", "{ a }", "{ b }", target="generic.choose")
            _, report = self.run_campaign(root, source, helpers.manifest(case), 4)
            rows = report["faults"]["trials"][0]["instances"]
            self.assertEqual(len(rows), 2)
            for row in rows:
                self.assertEqual(row["status"], "survived")
                diff = row["difference"]
                self.assertNotEqual(diff["args"][0], diff["args"][1])
                self.assertEqual(diff["before"]["value"], diff["args"][0])
                self.assertEqual(diff["after"]["value"], diff["args"][1])
                self.assertIn(row["id"], report["faults"]["uncovered"])

    def test_generic_fault_in_locked_aliased_provider(self):
        with tempfile.TemporaryDirectory(
            prefix="generic-locked-faults-", dir=helpers.TMPDIR
        ) as work:
            root = Path(work).resolve()
            helpers.fixture.fixture(root, app=APP, helper=PROVIDER)
            project = root / "semaprax.toml"
            result = subprocess.run(
                [helpers.SPX, "verify", "--contract-source", str(project)],
                cwd=root,
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(result.returncode, 0, (result.stdout, result.stderr))
            canonical = json.loads(result.stdout)["source"]
            before = "{\n    a\n}"
            self.assertEqual(canonical.count(before), 1)
            campaign = helpers.manifest(
                helpers.fault(
                    "return_second", before, "{\n    b\n}", target="vendor.math.choose"
                )
            )
            raw, report = self.run_campaign(root, project, campaign, 0)
            trial = report["faults"]["trials"][0]
            self.assertEqual(
                {tuple(row["type_arguments"]) for row in trial["instances"]},
                {("i64",), ("bool",)},
            )
            self.assertTrue(
                all(row["status"] == "rejected" for row in trial["instances"])
            )
            receipt = root / "receipt.json"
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
