#!/usr/bin/env python3
"""Opt-in project contract CLI regression; SPX, PY and TMPDIR are absolute."""

from functools import partial
import json
import os
from pathlib import Path
import shlex
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
PY = os.environ.get("PY", "")
TMPDIR = os.environ.get("TMPDIR", "")

PROVIDER = """module vendor.math;
@id("vendor.math.step") fn step(x:i64)->i64
    requires x >= 0
    ensures result == x
{ x }
@id("vendor.math.main") fn main()->i64 ensures result == 0 { 0 }
"""
APP = """module consumer.app;
use function @id("vendor.math.step") from vendor.math as step;
use function @id("first.value") from consumer.first.leaf as first;
use function @id("second.value") from consumer.second.leaf as second;
@id("consumer.main") fn main()->i64 ensures result == 3 {
    step(0) + first() + second()
}
"""
FIRST = """module consumer.first.leaf;
@id("first.value") fn value()->i64 ensures result == 1 { 1 }
"""
SECOND = """module consumer.second.leaf;
@id("second.value") fn value()->i64 ensures result == 2 { 2 }
"""
TESTS = """module consumer.tests;
@id("consumer.tests.main") fn main()->i64 ensures result == 0 { 0 }
"""
MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/first.spx", "src/second.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]

[dependencies]
vendor.math = "^1.0.0"

[dependency-sources]
vendor.math = "vendor/math.json"
"""


def command(root, *args):
    return subprocess.run(
        [SPX, *map(str, args)], cwd=root, capture_output=True, timeout=120
    )


def ok(root, *args):
    result = command(root, *args)
    if result.returncode:
        raise AssertionError((args, result.returncode, result.stderr, result.stdout))
    return result.stdout


def provider(root, text):
    path = root / "provider.spx"
    path.write_text(text)
    ok(root, "fmt", path)
    subject = ok(root, "package", "subject", path, "--version", "1.0.0")
    (root / "vendor/math.json").write_bytes(subject)


def fixture(root, app=APP, helper=PROVIDER, manifest=MANIFEST):
    (root / "src").mkdir()
    (root / "vendor").mkdir()
    for path, text in [
        ("src/app.spx", app),
        ("src/first.spx", FIRST),
        ("src/second.spx", SECOND),
        ("src/tests.spx", TESTS),
        ("semaprax.toml", manifest),
    ]:
        (root / path).write_text(text)
    provider(root, helper)
    ok(root, "fmt", ".")
    ok(root, "lock", ".", "--write")


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, PY, TMPDIR)),
    "absolute SPX, PY with z3, and TMPDIR required",
)
class LockedContracts(unittest.TestCase):
    def verify(self, root, code, *extra, diagnostic=None):
        out = command(
            root,
            "verify",
            "--contracts",
            "semaprax.toml",
            "--solver",
            PY,
            "--scratch",
            root,
            *extra,
        )
        self.assertEqual(out.returncode, code, (out.stdout, out.stderr))
        if code == 2:
            self.assertEqual(out.stdout, b"")
            if diagnostic:
                self.assertIn(diagnostic, out.stderr)
            return None, None
        return out.stdout, json.loads(out.stdout)

    def test_exercise_locked_provider(self):
        with tempfile.TemporaryDirectory(dir=TMPDIR) as work:
            root = Path(work).resolve()
            fixture(root)
            _, result = self.verify(
                root, 0, "--exercise", "--strict-coverage", "--full"
            )
            self.assertEqual(result["project"]["scope"], "scalar_entry")
            rows = result["exercise"]["functions"]
            self.assertEqual(
                {row["id"] for row in rows},
                {"vendor.math.step", "consumer.main", "first.value", "second.value"},
            )
            self.assertTrue(
                all(row["status"] == "passed" and row["cases"] for row in rows)
            )

    def test_tests_import_entry_helper(self):
        app = APP.replace(
            '@id("consumer.main")',
            '@id("consumer.entry_value") fn entry_value()->i64 ensures result == 3 { 3 }\n'
            '@id("consumer.main")',
        ).replace("step(0) + first() + second()", "step(0) + entry_value()")
        tests = """module consumer.tests;
use function @id("consumer.entry_value") from consumer.app as entry_value;
@id("consumer.tests.main") fn main()->i64 ensures result == 0 {
    if entry_value() == 3 { 0 } else { 1 }
}
"""
        with tempfile.TemporaryDirectory(prefix="locked-entry-import-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            fixture(root, app=app)
            (root / "src/tests.spx").write_text(tests)
            ok(root, "fmt", ".")
            ok(root, "lock", ".", "--write")
            _, result = self.verify(root, 0, "--exercise", "--strict-coverage", "--full")
            self.assertEqual(result["status"], "proved")
            self.assertEqual(result["project"]["scope"], "scalar_entry")
            self.assertIn(
                "consumer.entry_value",
                {row["id"] for row in result["project"]["declarations"]},
            )
            self.assertTrue(
                all(row["status"] == "passed" and row["cases"]
                    for row in result["exercise"]["functions"])
            )

    def test_test_root_cannot_import_app_main_or_hide_another_main(self):
        for module, target in [("consumer.app", "consumer.main"), ("consumer.first.leaf", "first.value")]:
            with self.subTest(module=module), tempfile.TemporaryDirectory(dir=TMPDIR) as work:
                root = Path(work).resolve()
                # Only the test can reach the extra provider, so entry
                # linkage cannot reject it before the test root is checked.
                app = APP.replace(
                    'use function @id("first.value") from consumer.first.leaf as first;', ''
                ).replace("first()", "1")
                fixture(root, app=app)
                if module == "consumer.first.leaf":
                    (root / "src/first.spx").write_text(
                        FIRST + '@id("first.main") fn main()->i64 { 0 }\n'
                    )
                (root / "src/tests.spx").write_text(
                    'module consumer.tests;\n'
                    f'use function @id("{target}") from {module} as other;\n'
                    '@id("consumer.tests.main") fn main()->i64 { other() }\n'
                )
                ok(root, "fmt", ".")
                message = f"workspace scalar provider module `{module}` may not declare `main`".encode()
                if module == "consumer.first.leaf":
                    # The unrelated main is already rejected at lock time.
                    failed = command(root, "lock", ".", "--write")
                    self.assertEqual(failed.returncode, 1)
                    self.assertIn(b"error[SPX-G172]: " + message, failed.stderr)
                else:
                    ok(root, "lock", ".", "--write")
                    self.verify(root, 2, "--full", diagnostic=b"SPX-G172: " + message)

    def test_project_receipt_replay_and_refusals(self):
        with tempfile.TemporaryDirectory(
            prefix="locked-contracts-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            fixture(root)
            receipt = root / "receipt.json"

            verify = partial(self.verify, root)
            summary_bytes, summary = verify(0)
            self.assertEqual(summary["schema"], "semaprax.project-contract-summary.v1")
            self.assertEqual(summary["status"], "proved")
            self.assertEqual(summary["authority"], "none")
            project = summary["project"]
            self.assertEqual(project["scope"], "scalar_entry")
            self.assertEqual(
                project["lock"],
                json.loads((root / "semaprax.lock").read_bytes())["digest"],
            )
            self.assertEqual(
                {row["id"]: row["module"] for row in project["declarations"]},
                {
                    "first.value": "consumer.first.leaf",
                    "second.value": "consumer.second.leaf",
                    "vendor.math.step": "vendor.math",
                    "consumer.main": "consumer.app",
                },
            )
            self.assertEqual(
                {row[0] for row in summary["functions"]},
                {row["id"] for row in project["declarations"]},
            )
            full, report = verify(0, "--full")
            self.assertEqual(
                report["schema"], "semaprax.project-contract-verification.v1"
            )
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["project"], project)
            self.assertEqual(report["source"], project["projection"])
            receipt.write_bytes(full)
            replay, _ = verify(0, "--replay", receipt)
            self.assertEqual(replay, summary_bytes)

            lock = root / "semaprax.lock"
            saved = lock.read_bytes()
            lock.write_bytes(saved + b" ")
            verify(2)
            lock.write_bytes(saved)

            if os.name == "posix":
                # Change the lock after a real solver has generated its output.
                wrapper = root / "drift"
                wrapper.write_text(
                    "#!/bin/sh\n"
                    + shlex.quote(PY)
                    + ' "$@" || exit 1\n'
                    + "printf ' ' >> "
                    + shlex.quote(str(lock))
                    + "\n"
                )
                wrapper.chmod(0o700)
                drift = command(
                    root,
                    "verify",
                    "--contracts",
                    "semaprax.toml",
                    "--solver",
                    wrapper,
                    "--scratch",
                    root,
                )
                self.assertEqual(lock.read_bytes(), saved + b" ")
                self.assertEqual((drift.returncode, drift.stdout), (2, b""))
                self.assertIn(b"SPX-J102", drift.stderr)
                lock.write_bytes(saved)

            # A changed provider cannot be verified against the original lock.
            provider(root, PROVIDER.replace("requires x >= 0", "requires x > 0"))
            verify(2)
            ok(root, "lock", ".", "--write")
            verify(2, "--replay", receipt)
            bad, failure = verify(3, "--full")
            self.assertEqual(failure["status"], "refuted")
            rows = failure["analysis"]["functions"]
            caller = next(row for row in rows if row["id"] == "consumer.main")
            witness = next(
                item["replay"]
                for item in caller["obligations"]
                if item["status"] == "refuted"
            )
            self.assertEqual(witness["mode"], "interpreter_trace")
            self.assertEqual(witness["failure"]["function"], "vendor.math.step")
            self.assertEqual(witness["failure"]["phase"], "requires")
            self.assertEqual(witness["status"]["code"], 1)

            receipt.write_bytes(bad)
            _, explained = verify(3, "--replay", receipt, "--explain")
            self.assertTrue(
                any(
                    f["id"] == "consumer.main" and f["phase"] == "requires"
                    for f in explained["failures"]
                )
            )

            # A false postcondition cannot justify the call. A checked overflow
            # must be reported in the helper even if the caller only passes 0.
            for body, phase, domain in [
                ("1", "ensures", "semaprax.contract.v1"),
                (
                    "if x == 9223372036854775807 { x + 1 } else { x }",
                    "body",
                    "semaprax.arithmetic.v1",
                ),
            ]:
                provider(root, PROVIDER.replace("{ x }", "{ " + body + " }"))
                ok(root, "lock", ".", "--write")
                _, refuted = verify(3, "--full")
                helper = next(
                    row
                    for row in refuted["analysis"]["functions"]
                    if row["id"] == "vendor.math.step"
                )
                failed = next(
                    item
                    for item in helper["obligations"]
                    if item["status"] == "refuted"
                )
                self.assertEqual(failed["replay"]["mode"], "interpreter_trace")
                self.assertEqual(failed["replay"]["failure"]["phase"], phase)
                self.assertEqual(failed["replay"]["status"]["domain_id"], domain)
                if phase == "body":
                    self.assertEqual(failed["args"], ["9223372036854775807"])

            # Identically named exports are accepted through distinct aliases above;
            # a duplicate local alias must not silently select either declaration.
            provider(root, PROVIDER)
            app = root / "src/app.spx"
            original_app = app.read_text()
            app.write_text(original_app.replace("as second;", "as first;"))
            duplicate = command(
                root,
                "verify",
                "--contracts",
                "semaprax.toml",
                "--solver",
                PY,
                "--scratch",
                root,
            )
            self.assertNotEqual(duplicate.returncode, 0)
            self.assertEqual(duplicate.stdout, b"")
            app.write_text(original_app)

            # Unsupported expressions fail closed after creating a fresh lock.
            provider(root, PROVIDER.replace("{ x }", "{ i64_from_usize(1usize) }"))
            ok(root, "lock", ".", "--write")
            out = command(
                root,
                "verify",
                "--contracts",
                "semaprax.toml",
                "--solver",
                PY,
                "--scratch",
                root,
            )
            self.assertIn(out.returncode, (2, 4), (out.stdout, out.stderr))
            if out.returncode == 2:
                self.assertEqual(out.stdout, b"")
            else:
                self.assertEqual(json.loads(out.stdout)["status"], "incomplete")

    def test_generic_instances_proof_and_replayed_failure(self):
        generic = """module vendor.math;
@id("vendor.math.choose") fn choose<T>(first:T, second:T)->T
    ensures result == first
{ first }
@id("vendor.math.main") fn main()->i64 ensures result == 0 { 0 }
"""
        app = """module consumer.app;
use function @id("vendor.math.choose") from vendor.math as choose;
@id("consumer.main") fn main()->i64 ensures result == 41 {
    let x = choose<i64>(41, 7);
    let flag = choose<bool>(true, false);
    if flag { x } else { 0 }
}
"""
        with tempfile.TemporaryDirectory(prefix="locked-generics-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            fixture(root, app, generic)
            receipt = root / "generic-receipt.json"
            verify = partial(self.verify, root)
            full, report = verify(0, "--full")
            self.assertEqual(report["status"], "proved")
            project = report["project"]
            self.assertEqual(project["generic_coverage"], "concrete_instances_only")
            (subject,) = project["subjects"]
            self.assertEqual(
                (subject["name"], subject["version"]), ("vendor.math", "1.0.0")
            )
            self.assertEqual(
                subject["subject_digest"],
                json.loads((root / "vendor/math.json").read_bytes())["digest"],
            )
            declaration = next(
                d for d in project["declarations"] if d["id"] == "vendor.math.choose"
            )
            self.assertEqual(declaration["path"], subject["source"])
            instances = project["instances"]
            self.assertEqual(len(instances), 2)
            self.assertEqual(len({r["instance"] for r in instances}), 2)
            self.assertEqual(
                {tuple(r["type_arguments"]) for r in instances}, {("i64",), ("bool",)}
            )
            rows = {r["id"]: r for r in report["analysis"]["functions"]}
            for instance in instances:
                self.assertEqual(instance["template"], "vendor.math.choose")
                self.assertEqual(rows[instance["id"]]["status"], "proved")
                self.assertEqual(
                    {k: rows[instance["id"]][k] for k in instance}, instance
                )
            receipt.write_bytes(full)
            _, replay = verify(0, "--replay", receipt)
            self.assertEqual(replay["project"], project)

            # A syntactically valid but incomplete or mismatched receipt is stale.
            for field in ("partial", "wrong_template"):
                changed = json.loads(full)
                bound = changed["project"]["instances"]
                if field == "partial":
                    bound.pop()
                else:
                    bound[0]["template"] = "vendor.math.other"
                receipt.write_bytes(
                    (
                        json.dumps(changed, sort_keys=True, separators=(",", ":"))
                        + "\n"
                    ).encode()
                )
                verify(2, "--replay", receipt, diagnostic=b"stale or changed receipt")
            receipt.write_bytes(full)

            # Keep the same result and change the actual type substitutions.
            path = root / "src/app.spx"
            path.write_text(
                app.replace("choose<bool>(true, false)", "choose<i64>(1, 0) == 1")
            )
            ok(root, "fmt", ".")
            verify(2, diagnostic=b"SPX-J123")
            ok(root, "lock", ".", "--write")
            verify(2, "--replay", receipt, diagnostic=b"stale or changed receipt")
            _, changed_report = verify(0, "--full")
            (single,) = changed_report["project"]["instances"]
            self.assertEqual(single["type_arguments"], ["i64"])

            # Mixed signed and unsigned instances are checked independently.
            path.write_text(
                app.replace(
                    "choose<bool>(true, false)",
                    "choose<usize>(1usize, 0usize) == 1usize && "
                    "choose<i32>(1i32, 0i32) == 1i32 && "
                    "choose<u8>(255u8, 0u8) == 255u8",
                )
            )
            ok(root, "fmt", ".")
            ok(root, "lock", ".", "--write")
            _, mixed = verify(0, "--full")
            self.assertEqual(
                {tuple(row["type_arguments"]) for row in mixed["project"]["instances"]},
                {("i64",), ("usize",), ("i32",), ("u8",)},
            )
            self.assertTrue(
                all(row["status"] == "proved" for row in mixed["analysis"]["functions"])
            )
            verify(2, "--replay", receipt, diagnostic=b"stale or changed receipt")

            path.write_text(app)
            ok(root, "fmt", ".")
            ok(root, "lock", ".", "--write")
            provider(root, generic.replace("{ first }", "{ second }"))
            verify(2, diagnostic=b"SPX-J123")
            ok(root, "lock", ".", "--write")
            bad_bytes, bad = verify(3, "--full")
            failed = [
                r
                for r in bad["analysis"]["functions"]
                if r.get("template") == "vendor.math.choose"
                and r["status"] == "refuted"
            ]
            self.assertEqual({r["id"] for r in failed}, {r["id"] for r in instances})
            for row in failed:
                obligation = next(
                    o for o in row["obligations"] if o["status"] == "refuted"
                )
                a, b = obligation["args"]
                self.assertNotEqual(a, b)
                trace = obligation["replay"]
                self.assertEqual(trace["mode"], "interpreter_wrapper")
                self.assertEqual(trace["failure"]["function"], row["id"])
                self.assertEqual(trace["failure"]["phase"], "ensures")
                self.assertEqual(trace["status"]["code"], 2)
            # Reproduce the same bad generic body for the unsigned instance.
            path.write_text(
                app.replace(
                    "choose<bool>(true, false)",
                    "choose<usize>(1usize, 0usize) == 1usize && "
                    "choose<i32>(1i32, 0i32) == 1i32 && "
                    "choose<u8>(255u8, 0u8) == 255u8",
                )
            )
            ok(root, "fmt", ".")
            ok(root, "lock", ".", "--write")
            _, unsigned = verify(3, "--full")
            failed_unsigned = [
                row
                for row in unsigned["analysis"]["functions"]
                if row.get("template") == "vendor.math.choose"
                and row["status"] == "refuted"
            ]
            self.assertEqual(
                {tuple(row["type_arguments"]) for row in failed_unsigned},
                {("i64",), ("usize",), ("i32",), ("u8",)},
            )
            for row in failed_unsigned:
                obligation = next(
                    item for item in row["obligations"] if item["status"] == "refuted"
                )
                self.assertEqual(obligation["replay"]["mode"], "interpreter_wrapper")
                self.assertEqual(obligation["replay"]["status"]["code"], 2)
            path.write_text(app)
            ok(root, "fmt", ".")
            ok(root, "lock", ".", "--write")
            receipt.write_bytes(bad_bytes)
            _, explain = verify(3, "--replay", receipt, "--explain")
            self.assertTrue(
                {r["id"] for r in failed}.issubset(
                    {r["id"] for r in explain["failures"]}
                )
            )


if __name__ == "__main__":
    unittest.main()
