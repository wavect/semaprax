"""Published-claim replay checks. Records here are parser fixtures, not evidence."""

import json
from pathlib import Path
import subprocess
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_operational_window as fixture  # noqa: E402
from test_operational_window import HOURS, at  # noqa: E402

SCRIPT = Path(__file__).resolve().parent / "operational_claims.py"


class OperationalClaims(unittest.TestCase):
    # Borrow the complete window fixture without inheriting its tests.
    report = fixture.OperationalWindow.report

    def setUp(self):
        fixture.OperationalWindow.setUp(self)
        self.qualified = {
            "id": "fixture-linux",
            "status": "qualified",
            "scenario": "issue-3990",
            "environment": "hosted",
            "owner": "fixture-owner",
            "revision": self.plan["bindings"]["revision"],
            "target": dict(self.plan["target"]),
            "evidence_url": fixture.URL,
            "records": {
                "directory": "linux",
                "release": self.release.name,
                "application": self.application.name,
                "workload": self.workload.name,
            },
        }
        self.experimental = {
            **{k: v for k, v in self.qualified.items() if k != "records"},
            "id": "fixture-macos",
            "status": "experimental",
            "target": {**self.plan["target"], "os": "macos"},
            "reason": "no hosted window recorded",
        }
        self.records = self.work / "records"
        self.records.mkdir()
        self.directory = self.records / "linux"
        self.claims = [self.qualified, self.experimental]

    def invoke(self, as_of=None):
        plan = json.dumps(self.plan).encode()
        self.evidence["plan_sha256"] = fixture.digest(plan)
        if not self.directory.exists():
            self.directory.mkdir()
            (self.work / "reports").rename(self.directory / "reports")
            for path in (self.release, self.application, self.workload):
                path.rename(self.directory / path.name)
        (self.directory / "plan.json").write_bytes(plan)
        (self.directory / "evidence.json").write_text(json.dumps(self.evidence))
        (self.directory / "release-manifest.json").write_text(json.dumps(self.manifest))
        register = self.work / "claims.json"
        register.write_text(
            json.dumps(
                {"schema": "semaprax.operational-claims.v1", "claims": self.claims}
            )
        )
        return subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(SCRIPT),
                "--register",
                str(register),
                "--records",
                str(self.records),
                "--as-of",
                as_of or at(HOURS + 24),
            ],
            capture_output=True,
            text=True,
            timeout=30,
        )

    def withdrawn(self, reason, as_of=None):
        proc = self.invoke(as_of)
        self.assertEqual(proc.returncode, 1, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertEqual(report["result"], "claims-withdrawn")
        self.assertIsNone(report["recheck_by"])
        row = report["claims"][0]
        self.assertEqual(
            (row["published_status"], row["status"]), ("qualified", "withdrawn")
        )
        self.assertTrue(row["reason"].startswith(f"{reason}:"), row["reason"])
        self.assertNotIn("expires_at", row)
        # Losing one claim must not hide or change the others.
        self.assertEqual(report["claims"][1]["status"], "experimental")

    def refused(self, code):
        proc = self.invoke()
        self.assertEqual(proc.returncode, 2, proc.stderr)
        self.assertEqual(proc.stdout, "")
        self.assertIn(f"refused: {code}:", proc.stderr)

    def test_current_claim_and_experimental_row_stay_explicit(self):
        proc = self.invoke()
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertEqual(report["authority"], "none")
        self.assertEqual(
            [row["status"] for row in report["claims"]], ["qualified", "experimental"]
        )
        self.assertEqual(report["recheck_by"], at(HOURS + 14 * 24))
        self.assertEqual(report["claims"][0]["expires_at"], report["recheck_by"])

    def test_unchanged_register_expires(self):
        boundary = at(HOURS + 14 * 24)
        self.assertEqual(self.invoke(boundary).returncode, 0)
        self.withdrawn("stale", as_of=at(HOURS + 14 * 24, 1))

    def test_replaced_release_bytes_withdraw(self):
        self.release.write_bytes(b"rebuilt fixture")
        self.withdrawn("artifact")

    def test_missing_evidence_withdraws(self):
        self.evidence["report_sha256"] = fixture.digest(b"never attached")
        self.withdrawn("input")

    def test_malformed_record_withdraws_only_its_claim(self):
        self.plan["scenario"] = ["issue-3990"]
        self.withdrawn("input")

    def test_new_open_blocker_withdraws(self):
        self.evidence["blockers"] = [
            {
                "id": "fixture-1",
                "owner": "fixture-owner",
                "mitigation": "writes paused",
                "status": "open",
            }
        ]
        self.withdrawn("criteria-unmet")

    def test_local_records_cannot_back_a_hosted_row(self):
        self.plan["environment"] = self.evidence["environment"] = "local"
        self.withdrawn("environment")

    def test_synthetic_local_result_cannot_qualify(self):
        self.plan["environment"] = self.evidence["environment"] = "local"
        self.qualified["environment"] = "local"
        self.evidence["origin"] = "synthetic"
        self.withdrawn("synthetic")

    def test_published_fields_must_match_records(self):
        changes = {
            "owner": "another-owner",
            "revision": fixture.digest(b"other")[7:47],
            "scenario": "issue-3991",
            "target": {**self.plan["target"], "arch": "aarch64"},
            "evidence_url": "https://github.com/wavect/semaprax/actions/runs/2",
        }
        for name, value in changes.items():
            with self.subTest(name=name):
                original = self.qualified[name]
                self.qualified[name] = value
                self.withdrawn("claim")
                self.qualified[name] = original

    def test_linked_record_directory_withdraws(self):
        self.assertEqual(self.invoke().returncode, 0)
        (self.records / "alias").symlink_to(self.directory)
        self.qualified["records"]["directory"] = "alias"
        self.withdrawn("input")

    def test_record_path_cannot_leave_the_root(self):
        self.qualified["records"]["directory"] = ".."
        self.refused("input")

    def test_contradictory_rows_refused(self):
        self.experimental["target"] = dict(self.qualified["target"])
        self.refused("duplicate")

    def test_experimental_row_needs_a_reason(self):
        del self.experimental["reason"]
        self.refused("incomplete")

    def test_unknown_status_refused(self):
        self.experimental["status"] = "production"
        self.refused("incomplete")

    def test_empty_register_refused(self):
        self.claims = []
        self.refused("incomplete")


if __name__ == "__main__":
    unittest.main()
