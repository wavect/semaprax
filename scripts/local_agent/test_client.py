"""Run with SPX and TMPDIR pointing at the built compiler and trusted scratch."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPX = Path(os.environ["SPX"]).resolve(strict=True)
INSPECT = {"operation": "inspect"}


class LocalAgent(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"])
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()
        shutil.copytree(HERE / "example", self.root / "example")
        self.policy = self.root / "example/policy.json"
        self.project = self.root / "example/app"
        self.before = self.inventory()

    def inventory(self):
        return {p: p.read_bytes() for p in self.project.rglob("*") if p.is_file()}

    def invoke(self, request, *, success=True, project=None, policy=None):
        data = request if isinstance(request, bytes) else json.dumps(request).encode()
        out = subprocess.run(
            [
                sys.executable,
                "-IB",
                HERE / "client.py",
                "--compiler",
                SPX,
                "--project",
                project or self.project,
                "--policy",
                policy or self.policy,
            ],
            input=data,
            capture_output=True,
            timeout=20,
        )
        self.assertEqual(out.stderr, b"")
        self.assertNotIn(str(self.root).encode(), out.stdout)
        self.assertNotIn(str(SPX).encode(), out.stdout)
        result = json.loads(out.stdout)
        self.assertEqual(out.returncode, 0 if success else 1, result)
        self.assertTrue(result["settled"], result)
        self.assertFalse(result["published"])
        if len(data) <= 65536:
            self.assertEqual(
                result["request_digest"], "sha256:" + hashlib.sha256(data).hexdigest()
            )
        return result

    def repair(self):
        inspected = self.invoke(INSPECT)
        self.assertEqual(
            [f["id"] for f in inspected["result"]["functions"] if f["editable"]],
            ["example.answer"],
        )
        return {
            "operation": "test",
            "policy_digest": inspected["policy_digest"],
            "image_revision": inspected["result"]["image_revision"],
            "target_id": "example.answer",
            "replacement": {"kind": "i64", "value": 42},
        }

    def test_candidate_replay_and_cancel(self):
        repair = self.repair()
        passed = self.invoke(repair)
        self.assertTrue(passed["result"]["passed"])
        self.assertTrue(passed["result"]["test_reaches_target"])
        self.assertTrue(passed["result"]["worker_settled"])
        self.assertEqual(
            passed["result"]["test_policy"],
            json.loads(self.policy.read_bytes())["host"]["test_policy"],
        )
        bad = self.invoke(
            {**repair, "replacement": {"kind": "i64", "value": 40}}, success=False
        )
        self.assertFalse(bad["result"]["passed"])
        self.assertNotEqual(
            passed["result"]["candidate_revision"], bad["result"]["candidate_revision"]
        )
        cancelled = self.invoke({**repair, "operation": "cancel"})
        self.assertEqual(cancelled["result"]["state"], "cancelled")
        self.assertTrue(cancelled["result"]["worker_settled"])
        self.assertEqual(cancelled["result"]["steps_used"], 0)
        self.assertEqual(cancelled["tree_digest"], passed["tree_digest"])
        self.assertEqual(
            cancelled["result"]["candidate_revision"],
            passed["result"]["candidate_revision"],
        )
        self.assertEqual(self.before, self.inventory())

    def test_authority_and_drift(self):
        request = self.repair()
        policy = self.policy.read_bytes()
        for change in (
            {"operation": "exec"},
            {"command": "true"},
            {"policy": {}},
            {"path": "../policy.json"},
            {"target_id": "example.test.answer"},
            {"target_id": "../src/tests.spx"},
            {"target_id": "example.main"},
            {"max_steps": 999999999},
        ):
            self.assertFalse(
                self.invoke({**request, **change}, success=False)["started"]
            )
        self.assertEqual(
            self.invoke(b'{"operation":"inspect","operation":"test"}', success=False)[
                "refused"
            ],
            "invalid JSON object",
        )
        self.assertEqual(
            self.invoke(b" " * 65537, success=False)["refused"], "request limit"
        )
        stale = self.invoke(
            {**request, "image_revision": "sha256:" + "0" * 64}, success=False
        )
        self.assertIn("stale", stale["refused"])
        self.assertEqual(self.policy.read_bytes(), policy)
        self.policy.write_bytes(policy + b" ")
        self.assertEqual(
            self.invoke(request, success=False)["refused"], "policy changed"
        )
        widened = json.loads(policy)
        widened["host"]["build_enabled"] = True
        self.policy.write_text(json.dumps(widened))
        self.assertEqual(
            self.invoke(INSPECT, success=False)["refused"], "host permissions refused"
        )
        self.assertEqual(self.before, self.inventory())

    def test_relocked_source_invalidates_previous_repair(self):
        repair = self.repair()
        target = self.project / "src/value.spx"
        target.write_text(target.read_text().replace("41", "39"))
        subprocess.run(
            [SPX, "lock", self.project, "--write"],
            check=True,
            capture_output=True,
            timeout=10,
        )
        before = self.inventory()
        self.assertIn("stale", self.invoke(repair, success=False)["refused"])
        self.assertNotEqual(self.repair()["image_revision"], repair["image_revision"])
        self.assertEqual(self.inventory(), before)

    def test_path_aliases_and_protected_policy(self):
        alias = self.root / "link"
        alias.symlink_to(self.project)
        self.assertEqual(
            self.invoke(INSPECT, project=alias, success=False)["refused"], "path alias"
        )
        inside = self.project / "policy.json"
        shutil.copyfile(self.policy, inside)
        self.assertIn(
            "protected", self.invoke(INSPECT, policy=inside, success=False)["refused"]
        )
        inside.unlink()
        for link in (os.link, os.symlink):
            link(self.policy, inside)
            self.assertFalse(self.invoke(INSPECT, success=False)["started"])
            inside.unlink()
        self.assertEqual(self.before, self.inventory())

    def test_host_limits(self):
        policy = json.loads(self.policy.read_bytes())
        for field, reason in (
            ("max_output_bytes", "output limit"),
            ("timeout_ms", "timeout"),
        ):
            self.policy.write_text(json.dumps({**policy, field: 1}))
            result = self.invoke(INSPECT, success=False)
            self.assertTrue(result["started"])
            self.assertEqual(result["refused"], reason)
        self.assertEqual(self.before, self.inventory())


if __name__ == "__main__":
    unittest.main()
