#!/usr/bin/env python3
"""Opt-in standalone and locked-package generic-template proof parity."""

from functools import partial
import itertools
import json
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
FIXTURE = runpy.run_path(str(HERE / "test-locked-contracts.py"))
SPX, PY, TMPDIR = (os.environ.get(name, "") for name in ("SPX", "PY", "TMPDIR"))
PROVER = HERE / "graph_review/prove_templates.py"
PROVIDER = """module vendor.math;
@id("vendor.math.step") fn step(x:i64)->i64 requires x >= 0 ensures result == x { x }
@id("vendor.math.identity") fn identity<T>(value:T)->T ensures result == value { value }
@id("vendor.math.select") fn select<T,U>(left:U,tag:T,right:U,flag:bool)->U
    ensures result == if flag { left } else { right }
{ if flag { left } else { right } }
@id("vendor.math.main") fn main()->i64 ensures result == 0 { 0 }
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, PY, TMPDIR)),
    "absolute SPX, PY with z3, and TMPDIR required",
)
class LockedTemplates(unittest.TestCase):
    def run_proof(self, root, code, *args):
        out = subprocess.run(
            [
                PY,
                "-IB",
                str(PROVER),
                "--compiler",
                SPX,
                "--scratch",
                str(root),
                *map(str, args),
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

    def test_three_distinct_classes_and_concrete_replay(self):
        with tempfile.TemporaryDirectory(prefix="three-classes-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            provider = (
                PROVIDER
                + """
@id("vendor.math.pair") fn pair<T>(x:T, y:T, z:T)->bool
    ensures result { x == y || y == z || x == z }
@id("vendor.math.unchecked") fn unchecked<T>(x:T)->T { x }
"""
            )
            FIXTURE["fixture"](root, helper=provider)
            args = (
                "--project",
                root / "semaprax.toml",
                "--package",
                "vendor.math",
                "--template",
            )
            _, unsupported = self.run_proof(root, 4, *args, "vendor.math.unchecked")
            self.assertEqual(
                unsupported["templates"][0]["reason"], "unsupported_template"
            )
            _, receipt = self.run_proof(root, 3, *args, "vendor.math.pair", "--compact")
            self.assertEqual(receipt["execution"], "not_checked")
            (row,) = receipt["templates"]
            self.assertEqual(row["partitions"], 5)
            model = row["obligations"][0]["countermodel"]
            values = [arg["value"] for arg in model]
            self.assertEqual(values, [0, 1, 2])

            # Independently execute every bool triple, then the actual i64 witness.
            # Both calls use the identical dependency subject.
            subject = root / "vendor/math.json"
            original = subject.read_bytes()

            def call(expression):
                app = (
                    FIXTURE["APP"]
                    .replace(
                        'use function @id("vendor.math.step") from vendor.math as step;',
                        'use function @id("vendor.math.pair") from vendor.math as pair;',
                    )
                    .replace("step(0)", f"(if {expression} {{ 0 }} else {{ -1 }})")
                )
                (root / "src/app.spx").write_text(app)
                FIXTURE["ok"](root, "fmt", ".")
                self.assertEqual(subject.read_bytes(), original)
                return FIXTURE["command"](root, "run", ".")

            triples = itertools.product(("false", "true"), repeat=3)
            checks = " && ".join(
                f"pair<bool>({', '.join(triple)})" for triple in triples
            )
            success = call(checks)
            self.assertEqual(
                (success.returncode, success.stdout), (0, b"3\n"), success.stderr
            )
            failure = call("pair<i64>(" + ", ".join(map(str, values)) + ")")
            self.assertEqual(failure.returncode, 1, failure.stderr)
            self.assertIn(b"ensures", failure.stderr)
            self.assertIn(b"pair", failure.stderr)

    def test_joined_program_lock_external_unused_template(self):
        with tempfile.TemporaryDirectory(
            prefix="joined-templates-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            # An imported list operation needs the joined linker. The
            # provider identity template remains unused by this entry.
            app = """module consumer.app;
use function @id("std.list.fold") from std.list as fold;
use function @id("std.list.range") from std.list as range;
use function @id("vendor.math.step") from vendor.math as step;
@id("consumer.plus") fn plus(x:i64,y:i64)->i64 {x+y}
@id("consumer.total") fn total(n:i64)->i64 {fold(range(0,n),0,plus)}
@id("consumer.main") fn main()->i64 {step(total(3))}
"""
            manifest = FIXTURE["MANIFEST"].replace(
                "[dependencies]", '[dependencies]\nstd.list = "^0.1.0"'
            )
            FIXTURE["fixture"](root, app=app, helper=PROVIDER, manifest=manifest)
            project = root / "semaprax.toml"
            lock = root / "semaprax.lock"
            lock_bytes = lock.read_bytes()
            self.assertEqual(
                json.loads(lock_bytes)["schema"], "semaprax.program-lock.v1"
            )
            args = (
                "--project",
                project,
                "--package",
                "vendor.math",
                "--template",
                "vendor.math.identity",
            )
            raw, report = self.run_proof(root, 0, *args)
            self.assertEqual(report["status"], "proved")
            self.assertEqual(len(report["templates"]), 1)
            self.assertEqual(report["templates"][0]["id"], "vendor.math.identity")
            self.assertEqual(report["templates"][0]["status"], "proved")
            self.assertEqual(report["templates"][0]["instances"], [])
            receipt = root / "joined-template-receipt.json"
            receipt.write_bytes(raw)
            replay, _ = self.run_proof(root, 0, *args, "--verify", receipt)
            self.assertEqual(replay, raw)
            lock.write_bytes(lock_bytes + b" ")
            self.run_proof(root, 2, *args)
            self.assertEqual(lock.read_bytes(), lock_bytes + b" ")

    def test_selected_unused_templates_and_receipt_drift(self):
        with tempfile.TemporaryDirectory(
            prefix="locked-templates-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            FIXTURE["fixture"](root, helper=PROVIDER)
            project, source = root / "semaprax.toml", root / "provider.spx"
            receipt = root / "receipt.json"

            run = partial(self.run_proof, root)

            standalone_raw, standalone = run(0, "--source", source)
            self.assertTrue(standalone_raw)
            standalone_rows = {row["id"]: row for row in standalone["templates"]}
            for id in ("vendor.math.identity", "vendor.math.select"):
                args = (
                    "--project",
                    project,
                    "--package",
                    "vendor.math",
                    "--template",
                    id,
                )
                raw, report = run(0, *args)
                self.assertEqual(report["status"], "proved")
                self.assertEqual(len(report["templates"]), 1)
                self.assertEqual(report["templates"][0], standalone_rows[id])
                self.assertEqual(report["templates"][0]["instances"], [])
                self.assertEqual(report["selection"], id)
                self.assertEqual(
                    report["project"]["subject_schema"],
                    "semaprax.offline-semantic-package-subject.v3",
                )
                self.assertEqual(
                    report["project"]["subject"],
                    json.loads((root / "vendor/math.json").read_bytes())["digest"],
                )
                self.assertEqual(report["execution"], "not_checked")
                self.assertEqual(report["equality"], "nonempty_equivalence_relations")
                receipt.write_bytes(raw)
                replay, _ = run(0, *args, "--verify", receipt)
                self.assertEqual(replay, raw)
                receipt.write_text("{broken")
                run(2, *args, "--verify", receipt)

            args = (
                "--project",
                project,
                "--package",
                "vendor.math",
                "--template",
                "vendor.math.identity",
            )
            for invalid in [
                ("--project", project, "--package", "vendor.math"),
                (
                    "--project",
                    project,
                    "--package",
                    "vendor.math",
                    "--template",
                    "missing",
                ),
                (
                    "--project",
                    project,
                    "--package",
                    "missing",
                    "--template",
                    "vendor.math.identity",
                ),
                ("--project", project, "--template", "vendor.math.identity"),
            ]:
                run(2, *invalid)
            raw, _ = run(0, *args)
            changed = json.loads(raw)
            changed["tools"]["review"]["locked_template.py"] = "stale"
            receipt.write_text(
                json.dumps(changed, sort_keys=True, separators=(",", ":")) + "\n"
            )
            run(2, *args, "--verify", receipt)
            receipt.write_bytes(raw)
            FIXTURE["provider"](
                root, PROVIDER.replace("requires x >= 0", "requires x >= 1")
            )
            run(2, *args)
            FIXTURE["ok"](root, "lock", ".", "--write")
            run(2, *args, "--verify", receipt)

            bad = PROVIDER
            # Refute a same-type two-argument selector with an independently valid body.
            bad += '\n@id("vendor.math.bad") fn bad<T>(a:T,b:T)->T ensures result == a { b }\n'
            FIXTURE["provider"](root, bad)
            FIXTURE["ok"](root, "lock", ".", "--write")
            _, refuted = run(
                3,
                "--project",
                project,
                "--package",
                "vendor.math",
                "--template",
                "vendor.math.bad",
            )
            self.assertEqual(refuted["templates"][0]["status"], "refuted")
            empty = (
                PROVIDER
                + '\n@id("vendor.math.empty") fn empty<T>(value:T)->T requires false ensures result == value { value }\n'
            )
            FIXTURE["provider"](root, empty)
            FIXTURE["ok"](root, "lock", ".", "--write")
            _, incomplete = run(
                4,
                "--project",
                project,
                "--package",
                "vendor.math",
                "--template",
                "vendor.math.empty",
            )
            self.assertEqual(incomplete["templates"][0]["status"], "incomplete")
            lock = root / "semaprax.lock"
            lock.write_bytes(lock.read_bytes() + b" ")
            run(
                2,
                "--project",
                project,
                "--package",
                "vendor.math",
                "--template",
                "vendor.math.empty",
            )


if __name__ == "__main__":
    unittest.main()
