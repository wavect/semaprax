#!/usr/bin/env python3
"""Required linked-entry proofs for a locked library publication.

Set SPX to an absolute compiler path, PY to an absolute trusted Python with
z3-solver 5.5.0.0 and TMPDIR to absolute private scratch. The selected Python
and solver run with your privileges. Credentials are random, exist only in the
scratch directory and grant nothing outside it. No network, signature or hosted
service is involved.

The producer and its pinned dependency both declare a local `value` and a local
`main`. Only their stable IDs tell them apart, and the evidence names IDs.

This is local evidence. An entry proof covers the pure scalar functions the
linker retains from the entry `main`, under the compiler graph, the checker's
translation and the solver. The exercises are interpreter runs of generated
inputs. Exports absent from the linked inventory, the test module and the provider's own entry point and
tests are outside it, and so are native and Wasm output and resource limits.
The record is unsigned and anyone who can write the store can forge it.
"""

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest import mock

PY = os.environ.get("PY", "")
_spec = importlib.util.spec_from_file_location(
    "package_project_fixture",
    Path(__file__).resolve().with_name("test-package-project.py"),
)
project = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(project)
SPX, DIGEST, inventory = project.SPX, project.DIGEST, project.inventory

ENTRY_PROOF = "semaprax.publish-entry-proof.v1"
FLAG = "--require-entry-proof"
WEAKER = "without required entry proof"
STALE_REVIEW = "approval does not match the current review"
CHANGED_INPUT = "pinned input base@1.0.0 differs from the published release"
# The publisher reports a verifier exit other than zero through this command.
UNPROVED = "verify --contracts"
DEPENDENCIES = {"base": "^1.0.0"}
# The same exercise budget the publisher uses: the verifier's default of 32.
EXERCISE_BUDGET = 32
VERIFY = ("--exercise", "--strict-coverage", "--full")

# The shared provider. Its entry point and test are never linked into `left`.
BASE = """module base;
@id("base.value") fn value() -> i64 ensures result == 40 { 40 }
@id("base.test_value") fn test_value() -> i64 { if value() == 40 { 0 } else { 1 } }
@id("base.main") fn main() -> i64 { 0 }
"""
# The same behavior and contract in other bytes.
BASE_OTHER_BYTES = BASE.replace("{ 40 }", "{ 39 + 1 }")
VALUE = '@id("NAME.value") fn value() -> i64 ensures result == 42 { base_value() + 2 }\n'
MAIN = '@id("NAME.main") fn main() -> i64 ensures result == 42 { value() }\n'
# `main` reaches `NAME.value` and through it `base.value`. `NAME.spare` is an
# retained export that nothing in the entry calls.
LEFT = (
    """module NAME;
use function @id("base.value") from base as base_value;
export v1 {
    function "NAME.spare";
    function "NAME.value";
    effects {}
}
"""
    + VALUE
    + '@id("NAME.spare") fn spare() -> i64 ensures result == 7 { 7 }\n'
    + MAIN
)
MANIFEST = project.LIBRARY_MANIFEST.replace(
    'web = ["NAME.value"]', 'web = ["NAME.spare", "NAME.value"]'
)
# The same proof obligations with another body for the linked function.
REORDERED = LEFT.replace("{ base_value() + 2 }", "{ 2 + base_value() }")
# A helper that is wrong for one admitted argument. The entry only passes 40,
# so the named test and `main` still produce 42.
NEEDLE = LEFT.replace(
    VALUE,
    """@id("NAME.adjust") fn adjust(x: i64) -> i64
    requires x >= 0 && x <= 1000000
    ensures result == x + 2
{ if x == 137338 { 0 } else { x + 2 } }
@id("NAME.value") fn value() -> i64 ensures result == 42 { adjust(base_value()) }
""",
)
# The linked entry point states no postcondition.
UNSTATED = LEFT.replace(MAIN, '@id("NAME.main") fn main() -> i64 { value() }\n')
for _changed in (BASE_OTHER_BYTES, MANIFEST, REORDERED, NEEDLE, UNSTATED):
    assert _changed not in (BASE, LEFT, project.LIBRARY_MANIFEST), _changed

LINKED = ["base.value", "left.main", "left.spare", "left.value"]


def fingerprint(path):
    with Path(path).open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


class EntryProofFixture(project.PackageProject):
    """The locked library fixture with contracts, without its unrelated tests."""

    def setUp(self):
        for name, value in (("BASE", BASE), ("LIBRARY_MANIFEST", MANIFEST)):
            patch = mock.patch.object(project, name, value)
            patch.start()
            self.addCleanup(patch.stop)
        super().setUp()

    def publish_project(
        self, name, approve=None, version="1.0.0", project=None, proof=False, **kw
    ):
        return self.tool(
            "publish-project", "--compiler", SPX, "--token-file", self.token,
            "--package", name, "--version", version,
            "--project", project or self.producer / name,
            *(("--approve", approve) if approve else ()),
            *((FLAG, PY) if proof else ()), **kw,
        )  # fmt: skip

    def left(self, source=LEFT):
        """A locked `left` over the published base whose named test passes."""
        leaf = (self.producer / "leaf", self.leaf["pin"])
        self.produce("left", "base", source, 42, leaf)
        return self.producer / "left"

    def record(self, name="left", version="1.0.0"):
        return self.store / f"releases/{name}@{version}.json"

    def verify(self, root):
        """Run the documented command on the project itself. Nothing is saved."""
        before = inventory(root)
        scratch = tempfile.mkdtemp(prefix="entry-verify-", dir=self.consumer)
        out = subprocess.run(
            [SPX, "verify", "--contracts", "semaprax.toml", "--solver", PY,
             "--scratch", scratch, *VERIFY],
            cwd=root, capture_output=True, timeout=600,
        )  # fmt: skip
        self.assertEqual(inventory(root), before)
        report = json.loads(out.stdout) if out.stdout else None
        return out.returncode, report, out.stderr

    def proved(self, receipt, functions=LINKED):
        """The evidence names exactly the linked functions and its tools."""
        self.assertNotIn("checks", receipt)
        self.assertNotIn("proof", receipt)
        held = receipt["entry_proof"]
        self.assertEqual(
            set(held),
            {"schema", "functions", "cases", "tests", "report", "test_report",
             "python", "solver"},
        )  # fmt: skip
        self.assertEqual(held["schema"], ENTRY_PROOF)
        self.assertEqual(held["functions"], sorted(functions))
        for key in ("cases", "tests"):
            self.assertIs(type(held[key]), int, key)
        # One named test. Strict coverage gives every function a case.
        self.assertEqual(held["tests"], 1)
        self.assertTrue(len(functions) <= held["cases"] <= EXERCISE_BUDGET, held)
        for key in ("report", "test_report", "python", "solver"):
            self.assertRegex(held[key], DIGEST)
        self.assertEqual(
            len({held[key] for key in ("report", "test_report", "solver")}), 3
        )
        self.assertEqual(held["python"], fingerprint(PY))
        self.assertEqual(receipt["compiler"], fingerprint(SPX))
        return held

    def stored(self, receipt, name="left", version="1.0.0"):
        """The release record is the receipt without its review and status."""
        release = {k: v for k, v in receipt.items() if k not in ("review", "status")}
        self.assertEqual(json.loads(self.record(name, version).read_bytes()), release)
        return release

    def forge(self, release, name="left", version="1.0.0"):
        self.record(name, version).write_text(
            json.dumps(release, sort_keys=True, separators=(",", ":")) + "\n"
        )


for _name in dir(project.PackageProject):
    if _name.startswith("test_"):
        # The loader skips attributes that are not callable.
        setattr(EntryProofFixture, _name, None)


@unittest.skipUnless(PY and Path(PY).is_absolute(), "absolute PY required")
class PackageEntryProof(EntryProofFixture):
    def test_review_and_matching_approval_bind_the_linked_entry_proof(self):
        root = self.left()
        tree = inventory(root)

        # The verifier's own scope: two functions named `value`, by stable ID.
        code, report, stderr = self.verify(root)
        self.assertEqual(code, 0, stderr)
        self.assertEqual(report["status"], "proved")
        self.assertEqual(report["project"]["scope"], "scalar_entry")
        declared = {row["id"] for row in report["project"]["declarations"]}
        self.assertEqual(declared, set(LINKED))
        self.assertEqual({row["id"] for row in report["exercise"]["functions"]}, declared)
        self.assertTrue(
            all(r["status"] == "passed" and r["cases"] for r in report["exercise"]["functions"])
        )

        plain = self.reviewed("left", DEPENDENCIES)
        self.assertNotIn("entry_proof", plain)
        review = self.reviewed("left", DEPENDENCIES, proof=True)
        held = self.proved(review)
        # The entry module retains spare, even though main does not call it.
        self.assertIn("left.spare", held["functions"])
        for outside in ("left.tests.test_value", "left.tests.main",
                        "base.main", "base.test_value"):  # fmt: skip
            self.assertNotIn(outside, held["functions"])
        self.assertEqual(self.reviewed("left", DEPENDENCIES, proof=True), review)
        self.assertNotEqual(review["review"], plain["review"])

        # Each approval belongs to the policy it was reviewed under.
        unchanged = inventory(self.store)
        self.publish_project("left", approve=plain["review"], proof=True, refuse=STALE_REVIEW)
        self.publish_project("left", approve=review["review"], refuse=STALE_REVIEW)
        self.assertEqual(inventory(self.store), unchanged)
        self.assertFalse(self.record().exists())

        done = self.publish_project("left", approve=review["review"], proof=True)
        self.assertEqual(done["status"], "published")
        self.assertEqual(done["review"], review["review"])
        self.assertEqual(self.proved(done), held)
        release = self.stored(done)
        self.assertEqual(release["entry_proof"], held)
        self.assertEqual(inventory(root), tree)

        # A proof retry proves again and arrives at the record already held.
        unchanged = inventory(self.store)
        again = {**done, "status": "already-published"}
        self.assertEqual(self.publish_project("left", proof=True), again)
        self.assertEqual(
            self.publish_project("left", approve=review["review"], proof=True), again
        )
        # An ordinary retry returns the stronger record and never lowers it.
        self.assertEqual(self.publish_project("left"), again)
        self.publish_project("left", approve=plain["review"], refuse=STALE_REVIEW)
        self.assertEqual(inventory(self.store), unchanged)
        self.assertEqual(inventory(root), tree)

        # Evidence that the fresh run does not reproduce is not accepted, and
        # it cannot sit beside the standalone single-file evidence.
        self.forge({**release, "entry_proof": {**held, "report": "sha256:" + "0" * 64}})
        unchanged = inventory(self.store)
        self.publish_project("left", proof=True, refuse="refused:")
        self.assertEqual(inventory(self.store), unchanged)
        sampled = {
            "schema": "semaprax.publish-checks.v1", "tests": 1, "properties": 1,
            "test_report": held["test_report"], "property_report": held["report"],
            "seed": 7, "max_cases": 64,
        }  # fmt: skip
        self.forge({**release, "checks": sampled})
        unchanged = inventory(self.store)
        for policy in (False, True):
            self.publish_project("left", proof=policy, refuse="refused:")
        self.assertEqual(inventory(self.store), unchanged)

    def test_weaker_release_is_never_upgraded_and_a_stale_approval_is_refused(self):
        root = self.left()
        following = self.producer / "left-next"
        shutil.copytree(root, following)
        ordinary = self.release("left", DEPENDENCIES)
        self.assertNotIn("entry_proof", ordinary)
        released = json.loads(self.record().read_bytes())
        self.assertNotIn("entry_proof", released)
        held = inventory(self.store)

        # The project would prove, but the held release never ran the solver.
        code, _, stderr = self.verify(root)
        self.assertEqual(code, 0, stderr)
        self.publish_project("left", proof=True, refuse=WEAKER)
        self.publish_project("left", approve=ordinary["review"], proof=True, refuse=WEAKER)
        self.assertEqual(inventory(self.store), held)
        retry = self.publish_project("left", approve=ordinary["review"])
        self.assertEqual(retry["status"], "already-published")
        self.assertNotIn("entry_proof", retry)

        # Evidence goes on a new version. Review it, then let the review go stale.
        where = {"version": "1.0.1", "project": following, "proof": True}
        self.revise(following, "left", 42, "1.0.1")
        first = self.reviewed("left", DEPENDENCIES, **where)
        proof = self.proved(first)
        source = following / "src/left.spx"
        self.edit(source, REORDERED.replace("NAME", "left"))
        stale = self.spx("lock", following, "--verify", success=False)
        self.assertIn(b"SPX-J123", stale.stderr)
        self.publish_project("left", approve=first["review"], refuse="SPX-J123", **where)
        self.spx("lock", following, "--write")
        self.spx("lock", following, "--verify")
        self.publish_project("left", approve=first["review"], refuse=STALE_REVIEW, **where)
        self.assertEqual(inventory(self.store), held)

        second = self.reviewed("left", DEPENDENCIES, **where)
        changed = self.proved(second)
        self.assertNotEqual(second["review"], first["review"])
        self.assertNotEqual(second["source"], first["source"])
        self.assertNotEqual(changed["report"], proof["report"])
        self.assertEqual(changed["python"], proof["python"])
        self.assertEqual(inventory(self.store), held)
        done = self.publish_project("left", approve=second["review"], **where)
        self.assertEqual(done["status"], "published")
        self.assertEqual(self.proved(done), changed)
        self.stored(done, version="1.0.1")

        # The weaker release is as it was, and still cannot claim the policy.
        self.assertEqual(self.record().read_bytes(), held["releases/left@1.0.0.json"])
        held = inventory(self.store)
        self.publish_project("left", proof=True, refuse=WEAKER)
        # Nor can evidence copied from the proved version into its record.
        self.forge({**released, "entry_proof": changed})
        forged = inventory(self.store)
        self.assertNotEqual(forged, held)
        self.publish_project("left", proof=True, refuse="refused:")
        self.assertEqual(inventory(self.store), forged)

    def test_changed_dependency_bytes_cannot_ride_a_review(self):
        root = self.left()
        tree = inventory(root)
        review = self.reviewed("left", DEPENDENCIES, proof=True)
        self.proved(review)
        held = inventory(self.store)

        pinned, digest = self.published("base")
        (vendored,) = [
            path for path in root.rglob("*") if path.is_file() and path.read_bytes() == pinned
        ]
        other = self.producer / "other.spx"
        self.edit(other, BASE_OTHER_BYTES)
        changed = self.spx("package", "subject", other, "--version", "1.0.0").stdout
        self.assertNotEqual(changed, pinned)
        self.assertNotEqual("sha256:" + hashlib.sha256(changed).hexdigest(), digest)

        # Other bytes under the reviewed lock are refused before any proof.
        vendored.write_bytes(changed)
        self.spx("lock", root, "--verify", success=False)
        for approve in (None, review["review"]):
            self.publish_project("left", approve=approve, proof=True, refuse="refused:")
        self.assertEqual(inventory(self.store), held)

        # A fresh lock makes the project consistent and its entry still proves,
        # but the store published other bytes for this coordinate.
        self.spx("lock", root, "--write")
        self.spx("lock", root, "--verify")
        self.spx("test", root)
        code, report, stderr = self.verify(root)
        self.assertEqual(code, 0, stderr)
        self.assertEqual(
            {row["id"] for row in report["project"]["declarations"]}, set(LINKED)
        )
        for approve in (None, review["review"]):
            self.publish_project("left", approve=approve, proof=True, refuse=CHANGED_INPUT)
            self.publish_project("left", approve=approve, refuse=CHANGED_INPUT)
        self.assertEqual(inventory(self.store), held)
        self.assertFalse(self.record().exists())

        # Restoring the pinned bytes restores the reviewed tree and its approval.
        vendored.write_bytes(pinned)
        self.spx("lock", root, "--write")
        self.assertEqual(inventory(root), tree)
        done = self.publish_project("left", approve=review["review"], proof=True)
        self.assertEqual(done["status"], "published")
        self.assertEqual(done["entry_proof"], review["entry_proof"])
        self.stored(done)

    def test_refuted_and_unstated_contracts_publish_nothing(self):
        root = self.left(NEEDLE)
        held = inventory(self.store)

        # The named test passes and the ordinary review accepts the project.
        plain = self.reviewed("left", DEPENDENCIES)
        self.assertNotIn("entry_proof", plain)
        code, report, stderr = self.verify(root)
        self.assertEqual(code, 3, stderr)
        self.assertEqual(report["status"], "refuted")
        rows = {row["id"]: row["status"] for row in report["analysis"]["functions"]}
        self.assertEqual(rows["left.adjust"], "refuted")
        self.assertEqual(rows["base.value"], "proved")
        for approve in (None, plain["review"]):
            self.publish_project("left", approve=approve, proof=True, refuse=UNPROVED)
        self.assertEqual(inventory(self.store), held)
        self.assertFalse(self.record().exists())

        # A linked function without a postcondition has nothing to prove.
        self.revise(root, "left", 42, source=UNSTATED)
        self.reviewed("left", DEPENDENCIES)
        code, report, stderr = self.verify(root)
        self.assertIn(code, (2, 4), (report, stderr))
        self.publish_project("left", proof=True, refuse="refused:")
        self.assertEqual(inventory(self.store), held)
        self.assertFalse(self.record().exists())

        # The refuted project can be published without the policy. That
        # release then never satisfies it.
        self.revise(root, "left", 42, source=NEEDLE)
        self.assertEqual(self.reviewed("left", DEPENDENCIES)["review"], plain["review"])
        done = self.publish_project("left", approve=plain["review"])
        self.assertEqual(done["status"], "published")
        self.assertNotIn("entry_proof", done)
        held = inventory(self.store)
        self.publish_project("left", proof=True, refuse=WEAKER)
        self.assertEqual(inventory(self.store), held)

    def test_partial_or_misdirected_verification_cannot_reach_approval(self):
        root = self.left()
        code, report, stderr = self.verify(root)
        self.assertEqual(code, 0, stderr)
        spec = importlib.util.spec_from_file_location("publisher", project.SCRIPT)
        publisher = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(publisher)
        subject = json.loads(self.spx("package", "subject", "--project", root).stdout)
        tests = self.spx("test", root, "--json").stdout
        binary = fingerprint(SPX)
        python = fingerprint(PY)

        def read(envelope):
            return publisher.entry_receipt(
                publisher.encoded(envelope), tests, root, subject["payload"],
                binary, python, publisher.Refused,
            )

        self.assertEqual(read(report)["functions"], sorted(LINKED))
        for label, change in (
            ("missing function", lambda x: x["exercise"]["functions"].pop()),
            ("missing case", lambda x: x["exercise"]["functions"][0].update(cases=[])),
            ("unproved", lambda x: x["analysis"]["functions"][0].update(status="incomplete")),
            ("weak policy", lambda x: x["exercise"].update(strict=False)),
            ("other input", lambda x: x["project"]["subjects"][0].update(file_digest=x["source"])),
            ("duplicate name", lambda x: x["project"]["declarations"][1].update(
                id=x["project"]["declarations"][0]["id"]
            )),
        ):
            with self.subTest(label=label):
                altered = json.loads(json.dumps(report))
                change(altered)
                with self.assertRaises(publisher.Refused):
                    read(altered)


if __name__ == "__main__":
    unittest.main()
