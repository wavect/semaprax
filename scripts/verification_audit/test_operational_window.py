"""Operating-window checks. Records here are parser fixtures, not evidence."""

from datetime import datetime, timedelta, timezone
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parent / "operational_window.py"
START = datetime(2026, 12, 1, tzinfo=timezone.utc)
HOURS = 7 * 24
URL = "https://github.com/wavect/semaprax/actions/runs/1"


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def at(hours=0, minutes=0):
    value = START + timedelta(hours=hours, minutes=minutes)
    return value.strftime("%Y-%m-%dT%H:%M:%SZ")


class OperationalWindow(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.work = Path(directory.name)
        (self.work / "reports").mkdir()
        self.release = self.work / "release.tar.gz"
        self.application = self.work / "application.tar"
        self.release.write_bytes(b"release fixture")
        self.application.write_bytes(b"application fixture")
        self.workload = self.work / "workload.json"
        self.workload.write_bytes(b"workload fixture")
        bindings = {
            "revision": hashlib.sha256(b"revision").hexdigest()[:40],
            "release_sha256": digest(b"release fixture"),
            "application_sha256": digest(b"application fixture"),
            "workload_sha256": digest(b"workload fixture"),
        }
        target = {
            "os": "linux",
            "os_version": "6.8",
            "arch": "x86_64",
            "runtime": "node 22.11.0",
            "browser": "not-applicable",
            "native_abi": "not-applicable",
            "device": "not-applicable",
            "tooling": "semaprax 0.15.0",
        }
        self.manifest = {
            "schema": "semaprax.release-manifest.v1",
            "commit": bindings["revision"],
            "artifacts": [
                {
                    "name": self.release.name,
                    "platform": "x86_64-unknown-linux-gnu",
                    "size": self.release.stat().st_size,
                    "digest": bindings["release_sha256"],
                }
            ],
        }
        self.plan = {
            "schema": "semaprax.operational-plan.v1",
            "declared_at": at(-1),
            "scenario": "issue-3990",
            "workload": "fixture ticket workflow",
            "environment": "hosted",
            "owner": "fixture-owner",
            "target": target,
            "bindings": bindings,
            "window_seconds": HOURS * 3600,
            "max_interval_seconds": 3600,
            "max_age_seconds": 14 * 86400,
            "criteria": {
                "max_incorrect": 0,
                "max_error_ppm": 1000,
                "max_unavailable_ppm": 5000,
                "max_p95_ms": 500,
                "max_peak_kib": 524288,
                "max_recovery_seconds": 900,
                "min_operations_per_hour": 60,
            },
        }
        self.evidence = {
            "schema": "semaprax.operational-evidence.v1",
            "scenario": "issue-3990",
            "environment": "hosted",
            "origin": "measured",
            "target": dict(target),
            "bindings": dict(bindings),
            "started_at": at(),
            "ended_at": at(HOURS),
            "source": URL,
            "report_sha256": self.report(b"window"),
            "intervals": [
                {
                    "started_at": at(hour),
                    "ended_at": at(hour + 1),
                    "operations": 100,
                    "errors": 0,
                    "incorrect": 0,
                    "unavailable_seconds": 0,
                    "p95_ms": 120,
                    "peak_kib": 90000,
                }
                for hour in range(HOURS)
            ],
            "drills": [
                {
                    "kind": kind,
                    "result": "passed",
                    "owner": "fixture-owner",
                    "started_at": at(24 + index),
                    "ended_at": at(24 + index, 10),
                    "report_sha256": self.report(kind.encode()),
                    "source": URL,
                }
                for index, kind in enumerate(
                    (
                        "deployment",
                        "rollback",
                        "restore",
                        "incident-report",
                        "vulnerability-response",
                    )
                )
            ],
            "blockers": [],
        }

    def report(self, data):
        value = digest(data)
        (self.work / "reports" / value.removeprefix("sha256:")).write_bytes(data)
        return value

    def invoke(self, claim="hosted", as_of=None):
        plan = json.dumps(self.plan).encode()
        self.evidence.setdefault("plan_sha256", digest(plan))
        (self.work / "plan.json").write_bytes(plan)
        (self.work / "evidence.json").write_text(json.dumps(self.evidence))
        (self.work / "manifest.json").write_text(json.dumps(self.manifest))
        return self.execute(claim, as_of)

    def execute(self, claim="hosted", as_of=None):
        return subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(SCRIPT),
                "--plan",
                str(self.work / "plan.json"),
                "--evidence",
                str(self.work / "evidence.json"),
                "--release-manifest",
                str(self.work / "manifest.json"),
                "--release",
                str(self.release),
                "--application",
                str(self.application),
                "--workload",
                str(self.workload),
                "--reports",
                str(self.work / "reports"),
                "--claim",
                claim,
                "--as-of",
                as_of or at(HOURS + 24),
            ],
            capture_output=True,
            text=True,
            timeout=30,
        )

    def refused(self, code, claim="hosted", as_of=None):
        self.assert_refused(self.invoke(claim, as_of), code)

    def assert_refused(self, proc, code):
        self.assertEqual(proc.returncode, 2, proc.stderr)
        self.assertEqual(proc.stdout, "")
        self.assertIn(f"refused: {code}:", proc.stderr)

    def unmet(self, criterion):
        proc = self.invoke()
        self.assertEqual(proc.returncode, 1, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertEqual(report["result"], "criteria-unmet")
        failed = {k for k, v in report["criteria"].items() if v == "unmet"}
        self.assertEqual(failed, {criterion})

    def test_complete_shape_is_recomputed_without_authority(self):
        proc = self.invoke()
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertEqual(report["authority"], "none")
        self.assertEqual(report["attestation"], "caller supplied")
        self.assertEqual(report["totals"]["operations"], HOURS * 100)
        self.assertEqual(report["expires_at"], at(HOURS + 14 * 24))

    def test_placeholder(self):
        self.plan["owner"] = "TBD"
        self.refused("placeholder")

    def test_placeholder_digest(self):
        self.plan["bindings"]["workload_sha256"] = "sha256:" + "0" * 64
        self.refused("placeholder")

    def test_stale(self):
        self.refused("stale", as_of=at(HOURS + 14 * 24, 1))

    def test_drill_outside_window_is_stale(self):
        self.evidence["drills"][0].update(started_at=at(-3), ended_at=at(-2))
        self.refused("stale")

    def test_unfinished_window(self):
        self.refused("incomplete", as_of=at(HOURS - 1))

    def test_unmeasured_values(self):
        self.evidence["intervals"][4]["p95_ms"] = None
        self.refused("unmeasured")

    def test_idle_interval_is_unmeasured(self):
        self.evidence["intervals"][4]["operations"] = 0
        self.refused("unmeasured")

    def test_unmeasured_drill(self):
        self.evidence["drills"][2]["result"] = "unmeasured"
        self.refused("unmeasured")

    def test_gap(self):
        del self.evidence["intervals"][4]
        self.refused("incomplete")

    def test_missing_drill(self):
        self.evidence["drills"].pop()
        self.refused("incomplete")

    def test_duplicate_interval(self):
        rows = self.evidence["intervals"]
        rows.insert(4, dict(rows[3]))
        self.refused("duplicate")

    def test_duplicate_drill(self):
        rows = self.evidence["drills"]
        rows.append(dict(rows[0]))
        self.refused("duplicate")

    def test_duplicate_report(self):
        rows = self.evidence["drills"]
        rows[1]["report_sha256"] = rows[0]["report_sha256"]
        self.refused("duplicate")

    def test_duplicate_json_key(self):
        self.assertEqual(self.invoke().returncode, 0)
        path = self.work / "evidence.json"
        path.write_text(
            path.read_text().replace("{", '{"origin": "synthetic", ', 1)
        )
        self.assert_refused(self.execute(), "duplicate")

    def test_different_evidence_binding(self):
        self.evidence["bindings"]["application_sha256"] = digest(b"other")
        self.refused("artifact")

    def test_different_distributed_bytes(self):
        self.application.write_bytes(b"rebuilt")
        self.refused("artifact")

    def test_archive_absent_from_manifest(self):
        self.manifest["artifacts"] = []
        self.refused("artifact")

    def test_different_release_revision(self):
        self.manifest["commit"] = hashlib.sha256(b"other").hexdigest()[:40]
        self.refused("artifact")

    def test_changed_report(self):
        name = self.evidence["report_sha256"].removeprefix("sha256:")
        (self.work / "reports" / name).write_bytes(b"changed")
        self.refused("artifact")

    def test_synthetic(self):
        self.evidence["origin"] = "synthetic"
        self.refused("synthetic")

    def test_local_records_cannot_become_hosted_or_physical(self):
        self.plan["environment"] = self.evidence["environment"] = "local"
        for claim in ("hosted", "physical"):
            with self.subTest(claim=claim):
                self.refused("environment", claim=claim)

    def test_local_evidence_under_hosted_plan(self):
        self.evidence["environment"] = "local"
        self.refused("environment")

    def test_loopback_source(self):
        self.evidence["source"] = "https://127.0.0.1/run/1"
        self.refused("local-only")

    def test_physical_claim_names_a_device(self):
        self.plan["environment"] = self.evidence["environment"] = "physical"
        self.refused("incomplete", claim="physical")

    def test_synthetic_local_result_keeps_its_labels(self):
        self.plan["environment"] = self.evidence["environment"] = "local"
        self.evidence["origin"] = "synthetic"
        proc = self.invoke("local")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertEqual(
            (report["environment"], report["origin"]), ("local", "synthetic")
        )

    def test_changed_plan(self):
        self.evidence["plan_sha256"] = digest(b"another plan")
        self.refused("plan")

    def test_criteria_declared_after_collection(self):
        self.plan["declared_at"] = at(1)
        self.refused("plan")

    def test_invalid_rate_criteria(self):
        self.plan["criteria"]["max_error_ppm"] = 1000001
        self.refused("criteria")

    def test_changed_workload_bytes(self):
        self.workload.write_bytes(b"different workload")
        self.refused("artifact")

    def test_symlink_workload_refused(self):
        self.workload.unlink()
        self.workload.symlink_to(self.application)
        self.refused("input")

    def test_wrong_result_is_retained(self):
        self.evidence["intervals"][9]["incorrect"] = 1
        self.unmet("correctness")

    def test_one_slow_hour_is_retained(self):
        self.evidence["intervals"][9]["p95_ms"] = 501
        self.unmet("latency")

    def test_slow_restore(self):
        self.evidence["drills"][2]["ended_at"] = at(26, 16)
        self.unmet("recovery")

    def test_failed_drill(self):
        self.evidence["drills"][4]["result"] = "failed"
        self.unmet("drills")

    def test_open_blocker(self):
        self.evidence["blockers"] = [
            {
                "id": "fixture-1",
                "owner": "fixture-owner",
                "mitigation": "writes paused",
                "status": "open",
            }
        ]
        self.unmet("blockers")


if __name__ == "__main__":
    unittest.main()
