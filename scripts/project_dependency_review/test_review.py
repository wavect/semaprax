"""Offline hostile controls and optional real compiler/Subject-v3 integration."""

import copy
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import review

SPX = os.getenv("SPX")
HELPER = os.getenv("SPX_SUBJECT_HELPER")


def fake_lock(payload):
    body = review.encode(payload)[:-1]
    envelope = dict(
        schema="semaprax.project-lock.v1",
        payload=payload,
        bytes=len(body),
        digest=review.digest(
            b"semaprax.project-lock.v1\0" + len(body).to_bytes(8, "little") + body
        ),
    )
    return review.encode(envelope)


def lock_payload():
    return dict(
        schema="semaprax.project-lock.v1",
        package={"name": "demo"},
        program_root="sha256:root",
        source={"files": []},
        dependencies=[],
        targets=[],
        capabilities=[],
    )


class Controls(unittest.TestCase):
    def test_lock_binding_and_hostile_json(self):
        wire = fake_lock(lock_payload())
        self.assertEqual(review.parse_lock(wire)["package"]["name"], "demo")
        for data in (
            wire.replace(b'"demo"', b'"evil"'),
            wire[:-1],
            b'{"schema":"x","schema":"y"}\n',
            b'{"v":NaN}\n',
        ):
            with self.assertRaises((ValueError, KeyError)):
                review.parse_lock(data)

    def test_dotted_toml_and_collision(self):
        self.assertEqual(
            review.flatten_table({"std": {"jobs": "=0.1.0"}, "std.io": "^1.0.0"}),
            {"std.jobs": "=0.1.0", "std.io": "^1.0.0"},
        )
        with self.assertRaises(ValueError):
            review.flatten_table({"std": {"jobs": "=0.1.0"}, "std.jobs": "=0.2.0"})

    def test_subject_changes_distinct_from_root_ranges(self):
        base = dict(
            declared=[{"name": "acme.vec", "range": "^1.0.0"}],
            subjects=[{"name": "acme.vec", "version": "1.0.0", "sha256": "a"}],
        )
        after = copy.deepcopy(base)
        after["subjects"][0]["sha256"] = "b"
        self.assertEqual([x["kind"] for x in review.changes(base, after)], ["subjects"])
        after["declared"][0]["range"] = "^2.0.0"
        self.assertEqual(
            [x["kind"] for x in review.changes(base, after)], ["declared", "subjects"]
        )

    def test_symlink_escape_and_duplicate_inputs_refused(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            (root / "semaprax.toml").write_text(
                'schema = "semaprax.manifest.v1"\n[modules]\nsources = ["../escape.spx"]\n'
            )
            with self.assertRaises(ValueError):
                review.inventory(root)
            (root / "semaprax.toml").write_text(
                'schema = "semaprax.manifest.v1"\n[modules]\nsources = ["escape.spx"]\n'
            )
            (root / "escape.spx").symlink_to("/dev/null")
            with self.assertRaises(ValueError):
                review.inventory(root)
            (root / "semaprax.toml").write_text(
                'schema = "semaprax.manifest.v1"\n[modules]\nsources = ["semaprax.toml"]\n'
            )
            with self.assertRaises(ValueError):
                review.inventory(root)

    def test_pages_bound_continuation_and_exact_bytes(self):
        rows = [
            dict(
                kind="declared",
                name=f"n{i}",
                before=None,
                after={"name": f"n{i}", "range": "^1.0.0"},
            )
            for i in range(2)
        ]
        doc = dict(
            compiler="c",
            before={"lock": "old"},
            after={"lock": "new"},
            changes=rows,
            package_changed=False,
            targets_changed=False,
            capabilities_changed=False,
        )
        full = review.encode(doc)
        complete = review.page(full, None, 10000)
        first = json.loads(review.page(full, None, len(complete) - 1))
        self.assertEqual(len(first["rows"]), 1)
        last = json.loads(review.page(full, first["next"], 10000))
        self.assertEqual(last["offset"], 1)
        self.assertIsNone(last["next"])
        for cursor in (
            "bad",
            "sha256:" + "0" * 64 + ":1",
            review.digest(full) + ":02",
            review.digest(full) + ":3",
        ):
            with self.assertRaises(ValueError):
                review.page(full, cursor, 10000)
        with self.assertRaises(ValueError):
            review.page(full, None, 1)

    def test_drift_between_compiler_calls_refuses(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            (root / "semaprax.toml").write_text(
                'schema = "semaprax.manifest.v1"\n[modules]\nsources = ["a.spx"]\n'
            )
            (root / "a.spx").write_bytes(b"old")
            payload = lock_payload()
            payload["source"]["files"] = [{"path": "a.spx"}]
            wire = fake_lock(payload)

            def drift(*args):
                (root / "a.spx").write_bytes(b"new")
                return wire

            with patch.object(review, "compiler_lock", side_effect=drift):
                with self.assertRaises(ValueError):
                    review.snapshot(Path("/compiler"), root, root, "binary")


@unittest.skipUnless(SPX and HELPER, "set SPX and SPX_SUBJECT_HELPER for real subjects")
class RealSubjects(unittest.TestCase):
    def test_two_subjects_and_tamper(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            compiler, helper = Path(SPX), Path(HELPER)
            self.assertTrue(compiler.is_absolute() and helper.is_absolute())
            projects = []
            for version in (1, 2):
                project = root / str(version)
                (project / "src").mkdir(parents=True)
                (project / "vendor").mkdir()
                dep = project / "dependency.spx"
                dep.write_text(f"""module acme.vec;

@id("acme.vec.sum")
fn sum() -> i64
{{
    {version}
}}

@id("acme.vec.main")
fn main() -> i64
{{
    sum()
}}
""")
                subject = subprocess.run(
                    [helper, dep, "acme.vec", "1.0.0"], capture_output=True, timeout=60
                )
                self.assertEqual(subject.returncode, 0, subject.stderr)
                (project / "vendor/acme-vec.subject.json").write_bytes(subject.stdout)
                (project / "src/app.spx").write_text("""module consumer.app;
use function @id("acme.vec.sum") from acme.vec as dependency_sum;

@id("consumer.public")
fn published() -> i64
{
    7
}

@id("consumer.main")
fn main() -> i64
{
    dependency_sum()
}
""")
                (project / "src/tests.spx").write_text("""module consumer.tests;
use function @id("acme.vec.sum") from acme.vec as dependency_sum;

@id("consumer.tests.main")
fn main() -> i64
{
    dependency_sum()
}
""")
                (
                    project / "semaprax.toml"
                ).write_text("""schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.public"]

[dependencies]
acme.vec = "^1.0.0"

[dependency-sources]
acme.vec = "vendor/acme-vec.subject.json"
""")
                projects.append(project)
            wire = review.generate(compiler, projects[0], projects[1], root)
            doc = json.loads(wire)
            self.assertEqual(doc["before"]["declared"], doc["after"]["declared"])
            self.assertEqual(
                [(x["kind"], x["name"]) for x in doc["changes"]],
                [("subjects", "acme.vec")],
            )
            self.assertNotEqual(
                doc["before"]["subjects"][0]["sha256"],
                doc["after"]["subjects"][0]["sha256"],
            )
            manifest_path = projects[1] / "semaprax.toml"
            original = manifest_path.read_text()
            manifest_path.write_text(original.replace("^1.0.0", "=1.0.0"))
            changed = json.loads(review.generate(compiler, *projects, root))
            self.assertEqual(
                [x["kind"] for x in changed["changes"]], ["declared", "subjects"]
            )
            manifest_path.write_text(original.replace("^1.0.0", "^2.0.0"))
            with self.assertRaisesRegex(
                ValueError, "candidate project: compiler refused project"
            ):
                review.generate(compiler, *projects, root)
            manifest_path.write_text(original)
            (projects[1] / "vendor/acme-vec.subject.json").write_bytes(b"{}")
            with self.assertRaises(ValueError):
                review.generate(compiler, projects[0], projects[1], root)


class Measurement(unittest.TestCase):
    def test_exact_page_counts_and_bytes(self):
        import measure

        rows = [
            dict(
                kind="declared",
                name="x",
                before=None,
                after={"name": "x", "range": "^1.0.0"},
            )
        ]
        full = review.encode(
            dict(
                compiler="c",
                before={"lock": "old"},
                after={"lock": "new"},
                changes=rows,
                total=1,
                package_changed=False,
                targets_changed=False,
                capabilities_changed=False,
            )
        )
        with patch.object(review, "generate", return_value=full):
            doc = measure.measure(
                Path("/compiler"), Path("/old"), Path("/new"), Path("/tmp"), 8192
            )
        self.assertEqual(doc["full"]["bytes"], len(full))
        self.assertEqual(doc["total"], 1)
        self.assertEqual(len(doc["pages"]), 1)
        self.assertEqual(doc["page_bytes"], doc["pages"][0]["bytes"])
