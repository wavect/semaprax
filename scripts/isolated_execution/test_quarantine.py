"""Quarantine after unconfirmed teardown. Uses stand-in runners, with no VM,
compiler, container CLI or network."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import grants
import mcp
import quarantine
import run

SOURCE = b"module sample.calc;\n"
DIGEST = hashlib.sha256(SOURCE).hexdigest()
TOKENS = {"alice": "a" * 64, "bob": "b" * 64}
OK = {
    "schema": "semaprax.isolated.v1",
    "image": run.PIN,
    "compiler_sha256": run.COMPILER,
    "source_sha256": DIGEST,
    "operation": "check",
    "removed": True,
    "status": "ok",
    "code": None,
    "value": None,
}


def reply(exit_code=0, **changes):
    return (
        "import sys\nsys.stdin.buffer.read()\n"
        f"print({json.dumps(OK | changes)!r})\nsys.exit({exit_code})\n"
    )


class QuarantineTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name).resolve()
        self.state = root / "state"
        self.state.mkdir(mode=0o700)
        self.runner = root / "run.py"
        self.marker = self.state / grants.MARKER
        policy = self.state / "grants.json"
        records = [
            {
                "id": str(number) * 32,
                "principal": name,
                "token_sha256": hashlib.sha256(token.encode()).hexdigest(),
                "source_sha256": DIGEST,
                "compiler_sha256": run.COMPILER,
                "operation": "check",
                "expires": int(time.time()) + 3600,
                "uses": 32,
            }
            for number, (name, token) in enumerate(TOKENS.items(), 1)
        ]
        policy.write_text(json.dumps({"grants": records}), encoding="utf-8")
        policy.chmod(0o600)
        self.args = SimpleNamespace(state=self.state, compiler="/unused", timeout=1)
        self.respond = mock.Mock()
        self.cli = mock.Mock(return_value=b"unrelated\n")
        for target, name, fake in (
            (mcp, "HERE", root),
            (mcp, "respond", self.respond),
            (run.Budget, "cli", self.cli),
        ):
            patch = mock.patch.object(target, name, fake)
            patch.start()
            self.addCleanup(patch.stop)

    def job(self, script):
        self.runner.write_text(script, encoding="utf-8")
        job = mcp.Job(1, self.args, TOKENS["alice"], "check", SOURCE, DIGEST)
        self.addCleanup(job.stack.close)
        return job

    def finish(self, job):
        deadline = time.monotonic() + 10
        while not job.step():
            self.assertLess(time.monotonic(), deadline)
            time.sleep(0.01)
        job.stack.close()

    def admit_bob(self):
        return grants.admit(self.state, TOKENS["bob"], "check", DIGEST, run.COMPILER)

    def assert_quarantined(self):
        self.assertEqual(self.marker.read_bytes(), b"")
        with self.assertRaisesRegex(grants.Denied, "^QUARANTINED$"):
            with self.admit_bob():
                self.fail("admitted beside an unreclaimed invocation")
        self.assertEqual(list(self.state.glob("spent-" + "2" * 32 + "*")), [])

    def assert_clean(self):
        self.assertFalse(self.marker.exists())
        with self.admit_bob() as principal:
            self.assertEqual(principal, "bob")

    def test_confirmed_outcomes_release_the_next_tenant(self):
        for script in (
            reply(),
            reply(1, status="refused", code="SPX-E001"),
            # Refused before any VM was created, so nothing was removed.
            reply(1, status="refused", code="COMPILER_DRIFT", removed=False),
            reply(2, status="error", code="CANCELLED"),
        ):
            with self.subTest(script):
                self.finish(self.job(script))
                self.assert_clean()

    def test_unconfirmed_outcomes_quarantine_without_charging(self):
        leftover = f"import os\nos.mkdir({str(self.state / 'spx-left')!r})\n"
        for label, script in {
            "teardown": reply(2, status="error", code="TEARDOWN", removed=False),
            "no receipt": "import sys\nsys.exit(2)\n",
            "killed": "import os\nos.kill(os.getpid(), 9)\n",
            "partial receipt": "print('{')\n",
            "uncertified success": reply(removed=False),
            "exit mismatch": reply(1),
            "scratch": leftover + reply(),
        }.items():
            with self.subTest(label):
                self.finish(self.job(script))
                self.assert_quarantined()
                for path in self.state.glob("spx-*"):
                    self.assertEqual(quarantine.recover(self.state), "SCRATCH_PRESENT")
                    path.rmdir()
                self.assertEqual(quarantine.recover(self.state), "RECOVERED")
                self.assertFalse(self.marker.exists())

    def test_cancel_before_the_runner_begins_is_clean(self):
        # A client must not be able to quarantine others by cancelling early.
        job = self.job("import time\ntime.sleep(30)\n")
        job.cancel()
        self.finish(job)
        self.respond.assert_not_called()
        self.assert_clean()

    def test_shutdown_reads_the_final_receipt(self):
        ready = self.state.parent / "ready"
        script = (
            "import pathlib, signal, sys, time\n"
            f"signal.signal(signal.SIGTERM, lambda *_: (print({json.dumps(OK | {'status': 'error', 'code': 'CANCELLED'})!r}), sys.exit(2)))\n"
            f"pathlib.Path({str(ready)!r}).touch()\n"
            "time.sleep(30)\n"
        )
        job = self.job(script)
        deadline = time.monotonic() + 10
        while not ready.exists():
            self.assertLess(time.monotonic(), deadline)
            time.sleep(0.01)
        job.stack.close()
        self.assert_clean()

    def test_failed_launch_is_clean(self):
        with mock.patch.object(mcp.subprocess, "Popen", side_effect=OSError()):
            with self.assertRaises(OSError):
                self.job("")
        self.assert_clean()

    def test_surviving_runner_blocks_recovery(self):
        with quarantine.guard(self.state) as guard:
            runner = subprocess.Popen(
                [sys.executable, "-I", "-c", "import sys; sys.stdin.read()"],
                stdin=subprocess.PIPE,
                pass_fds=(guard.descriptor,),
            )
            self.addCleanup(runner.wait)
            self.addCleanup(runner.stdin.close)
            guard.launched()
        # Leaving unsettled closes the descriptor, as a killed server would.
        self.assert_quarantined()
        self.assertEqual(quarantine.recover(self.state), "RUNNER_ACTIVE")
        self.cli.assert_not_called()
        runner.stdin.close()
        runner.wait(10)
        self.assertEqual(quarantine.recover(self.state), "RECOVERED")
        self.assert_clean()

    def test_recovery_needs_a_clean_inventory(self):
        self.assertEqual(quarantine.recover(self.state), "CLEAN")
        with quarantine.guard(self.state) as guard:
            guard.launched()
        for effect, code in (
            ([run.Fault("CONTAINER_FAILED")], "INSPECTION_FAILED"),
            ([b"unrelated\nspx-" + b"c" * 32 + b"\n"], "VM_PRESENT"),
        ):
            with self.subTest(code):
                self.cli.side_effect = effect
                self.assertEqual(quarantine.recover(self.state), code)
                self.assert_quarantined()
        self.cli.side_effect = None
        with self.admit_slot():
            self.assertEqual(quarantine.recover(self.state), "BUSY")
        self.assertEqual(quarantine.recover(self.state), "RECOVERED")
        self.assert_clean()

    def admit_slot(self):
        """Hold the slot alone, as a live session would."""
        slot = (self.state / grants.SLOT).open("r+b")
        grants.fcntl.flock(slot, grants.fcntl.LOCK_EX | grants.fcntl.LOCK_NB)
        return slot


if __name__ == "__main__":
    unittest.main()
