"""Exercise local grant admission without a compiler or VM."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import grants


def digest(value):
    return hashlib.sha256(value.encode("ascii")).hexdigest()


ALICE = "a" * 64
BOB = "b" * 64
SOURCE = digest("approved source")
COMPILER = digest("pinned compiler")


class GrantTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.state = Path(directory.name).resolve()
        self.state.chmod(0o700)
        self.policy = self.state / "grants.json"
        self.alice = {
            "id": "1" * 32,
            "principal": "alice",
            "token_sha256": digest(ALICE),
            "source_sha256": SOURCE,
            "compiler_sha256": COMPILER,
            "operation": "check",
            "expires": int(time.time()) + 3600,
            "uses": 1,
        }
        self.bob = dict(
            self.alice, id="2" * 32, principal="bob", token_sha256=digest(BOB)
        )
        self.write_policy(self.alice)

    def write_policy(self, *records):
        self.policy.write_text(json.dumps({"grants": records}), encoding="utf-8")
        self.policy.chmod(0o600)

    def admit(self, token=ALICE, operation="check", source=SOURCE, compiler=COMPILER):
        return grants.admit(self.state, token, operation, source, compiler)

    def refused(self, code="DENIED", **request):
        with self.assertRaises(grants.Denied) as error:
            with self.admit(**request):
                self.fail("refused request entered the protected context")
        self.assertEqual(str(error.exception), code)

    def fresh_session(self, token, expected):
        # Bound the wait so a blocking lock regression cannot hang the suite.
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(Path(__file__).resolve()),
                "--probe",
                str(self.state),
            ],
            input=token,
            capture_output=True,
            text=True,
            timeout=5,
            check=True,
        )
        self.assertEqual(result.stdout, expected + "\n")
        self.assertEqual(result.stderr, "")

    def test_exact_consent_and_revocation(self):
        for request in (
            {"token": ""},
            {"token": BOB},
            {"operation": "interpret"},
            {"source": digest("changed")},
            {"compiler": digest("replacement")},
        ):
            with self.subTest(field=next(iter(request))):
                self.refused(**request)
        self.write_policy(dict(self.alice, expires=int(time.time()) - 1))
        self.refused()
        self.write_policy(dict(self.alice, uses=2))
        with self.admit() as principal:
            self.assertEqual(principal, "alice")
        self.write_policy(self.bob)
        self.refused()
        self.policy.unlink()
        self.refused()

    def test_ambiguous_policy(self):
        for second in (
            dict(self.bob, id=self.alice["id"]),
            dict(self.alice, id=self.bob["id"]),
            dict(self.bob, token_sha256=digest(ALICE), operation="interpret"),
        ):
            with self.subTest(second=second):
                self.write_policy(self.alice, second)
                self.refused()

    def test_malformed_policy_rejects_even_a_valid_matching_record(self):
        for change in (
            {"uses": True},
            {"uses": 0},
            {"uses": 33},
            {"expires": 1.5},
            {"principal": "Bob"},
            {"id": "x" * 32},
            {"operation": "run"},
            {"source_sha256": "0"},
            {"token_sha256": "A" * 64},
            {"extra": 1},
        ):
            with self.subTest(change=change):
                self.write_policy(self.alice, dict(self.bob, **change))
                self.refused()
        for raw in ("{", '{"grants":[]}', '{"grants":[{}]}', "null"):
            with self.subTest(raw=raw):
                self.policy.write_text(raw, encoding="utf-8")
                self.refused()

    def test_private_modes(self):
        self.policy.chmod(0o644)
        self.refused()
        self.policy.chmod(0o600)
        self.state.chmod(0o755)
        self.refused()
        self.state.chmod(0o700)
        with self.admit() as principal:
            self.assertEqual(principal, "alice")

    def test_cancelled_use_survives_restart_and_policy_edit(self):
        class Cancelled(Exception):
            pass

        with self.assertRaises(Cancelled):
            with self.admit() as principal:
                self.assertEqual(principal, "alice")
                raise Cancelled()
        self.fresh_session(ALICE, "EXHAUSTED")
        self.write_policy(dict(self.alice, expires=self.alice["expires"] + 60))
        self.refused("DENIED")  # Reusing a spent ID with an edited record is invalid.
        self.write_policy(self.alice)
        self.refused("EXHAUSTED")

    def test_shared_slot_and_independent_allowances(self):
        self.write_policy(self.alice, self.bob)
        with self.admit() as principal:
            self.assertEqual(principal, "alice")
            self.fresh_session(BOB, "BUSY")
        self.refused("EXHAUSTED")
        with self.admit(token=BOB) as principal:
            self.assertEqual(principal, "bob")
        self.fresh_session(BOB, "EXHAUSTED")

    def test_separate_operations_for_one_principal(self):
        self.write_policy(
            self.alice, dict(self.alice, id="3" * 32, operation="interpret", uses=2)
        )
        with self.admit() as principal:
            self.assertEqual(principal, "alice")
        for _ in range(2):
            with self.admit(operation="interpret") as principal:
                self.assertEqual(principal, "alice")
        self.refused("EXHAUSTED", operation="interpret")


if __name__ == "__main__":
    if sys.argv[1:2] == ["--probe"]:
        try:
            with grants.admit(
                Path(sys.argv[2]), sys.stdin.read(), "check", SOURCE, COMPILER
            ) as name:
                print(name)
        except grants.Denied as denial:
            print(denial)
    else:
        unittest.main()
