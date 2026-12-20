"""Offline hostile controls and optional real compiler/Subject-v3 integration."""

import copy
import json
import os
from pathlib import Path
import subprocess
import sys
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

    def test_impact_diamond_edges_paths_and_refusals(self):
        def subject(name, deps=(), digest="a"):
            return dict(
                name=name,
                sha256=digest,
                dependencies=[
                    dict(package=package, range=requirement)
                    for package, requirement in deps
                ],
            )

        old = dict(
            declared=[dict(name="a", range="^1")],
            subjects=[
                subject("a", [("b", "^1"), ("c", "^1")]),
                subject("b", [("d", "^1")]),
                subject("c", [("d", "^1")]),
                subject("d"),
            ],
        )
        new = copy.deepcopy(old)
        new["subjects"][1]["dependencies"][0]["range"] = "=1"
        new["subjects"][3]["sha256"] = "b"
        rows = review.impact_changes(old, new)
        self.assertIn(
            dict(kind="requirement", source="b", name="d", before="^1", after="=1"),
            rows,
        )
        impact = next(
            row for row in rows if row["kind"] == "impact" and row["name"] == "d"
        )
        self.assertEqual(impact["before"], [["a", "b", "d"], ["a", "c", "d"]])
        self.assertEqual(impact["before"], impact["after"])
        removed = copy.deepcopy(new)
        removed["subjects"][0]["dependencies"].pop()
        removed["subjects"] = [row for row in removed["subjects"] if row["name"] != "c"]
        removed["subjects"][-1]["sha256"] = "c"
        rows = review.impact_changes(new, removed)
        impact = next(
            row for row in rows if row["kind"] == "impact" and row["name"] == "d"
        )
        self.assertEqual(impact["after"], [["a", "b", "d"]])
        for mutation in ("duplicate", "missing", "cycle", "malformed"):
            bad = copy.deepcopy(old)
            deps = bad["subjects"][0]["dependencies"]
            if mutation == "duplicate":
                deps.append(copy.deepcopy(deps[0]))
            elif mutation == "missing":
                deps.append(dict(package="missing", range="^1"))
            elif mutation == "cycle":
                bad["subjects"][3]["dependencies"].append(dict(package="a", range="^1"))
            else:
                deps.append(dict(package="x"))
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                review.impact_graph(bad)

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
    def test_real_diamond_impact_and_stale_receipt(self):
        import measure

        with tempfile.TemporaryDirectory() as temp:
            scratch = Path(temp).resolve()
            projects = []
            for side in (0, 1):
                project = scratch / str(side)
                (project / "src").mkdir(parents=True)
                (project / "vendor").mkdir()
                edges = {
                    "acme.a": [("acme.b", "^1.0.0"), ("acme.c", "^1.0.0")],
                    "acme.b": [("acme.d", "=1.0.0" if side else "^1.0.0")],
                    "acme.c": [("acme.d", "^1.0.0")],
                    "acme.d": [],
                }
                for name, requirements in edges.items():
                    source = project / (name + ".spx")
                    value = 2 if name == "acme.d" and side else 1
                    source.write_text(f"""module {name};

@id("{name}.value")
fn value() -> i64
{{
    {value}
}}

@id("{name}.main")
fn main() -> i64
{{
    value()
}}
""")
                    args = [HELPER, str(source), name, "1.0.0"]
                    args.extend(
                        package + "=" + constraint
                        for package, constraint in requirements
                    )
                    generated = subprocess.run(args, capture_output=True, timeout=60)
                    self.assertEqual(generated.returncode, 0, generated.stderr)
                    (project / "vendor" / (name + ".json")).write_bytes(
                        generated.stdout
                    )
                (project / "src/tests.spx").write_text("""module consumer.tests;

@id("consumer.tests.main")
fn main() -> i64
{
    0
}
""")
                (project / "src/app.spx").write_text("""module consumer.app;
use function @id("acme.a.value") from acme.a as dependency_value;

@id("consumer.public")
fn published() -> i64
{
    7
}

@id("consumer.main")
fn main() -> i64
{
    dependency_value()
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
acme.a = "^1.0.0"

[dependency-sources]
acme.a = "vendor/acme.a.json"
acme.b = "vendor/acme.b.json"
acme.c = "vendor/acme.c.json"
acme.d = "vendor/acme.d.json"
""")
                projects.append(project)

            wire = review.generate(Path(SPX), *projects, scratch, impact=True)
            report = json.loads(wire)
            self.assertEqual(len(report["before"]["subjects"]), 4)
            self.assertIn(
                dict(
                    kind="requirement",
                    source="acme.b",
                    name="acme.d",
                    before="^1.0.0",
                    after="=1.0.0",
                ),
                report["changes"],
            )
            impact = next(
                row
                for row in report["changes"]
                if row["kind"] == "impact" and row["name"] == "acme.d"
            )
            paths = [["acme.a", "acme.b", "acme.d"], ["acme.a", "acme.c", "acme.d"]]
            self.assertEqual(impact["before"], paths)
            self.assertEqual(impact["after"], paths)
            # Exercise the v2 cursor on a real graph, including refusal on
            # mixed receipt versions and full inventory reconstruction.
            first = json.loads(review.page(wire, None, 2048))
            self.assertEqual(
                first["schema"], "semaprax.project-dependency-review-page.v2"
            )
            self.assertIsNotNone(first["next"])
            stale = review.encode(
                {**report, "schema": "semaprax.project-dependency-review.v1"}
            )
            with self.assertRaisesRegex(ValueError, "stale"):
                review.page(stale, first["next"], 2048)
            replayed = first["rows"][:]
            while first["next"]:
                part = review.page(wire, first["next"], 2048)
                self.assertLessEqual(len(part), 2048)
                first = json.loads(part)
                self.assertEqual(first["offset"], len(replayed))
                replayed.extend(first["rows"])
            self.assertEqual(replayed, report["changes"])
            measurement = measure.measure(
                Path(SPX), *projects, scratch, 8192, impact=True
            )
            self.assertEqual(measurement["total"], report["total"])
            self.assertTrue(all(page["bytes"] <= 8192 for page in measurement["pages"]))
            print(
                "diamond impact measurement: " + json.dumps(measurement, sort_keys=True)
            )

            receipt = scratch / "receipt.json"
            receipt.write_bytes(wire)
            command = [
                sys.executable,
                "-I",
                "-B",
                str(Path(review.__file__).resolve()),
                "--compiler",
                SPX,
                "--before",
                str(projects[0]),
                "--after",
                str(projects[1]),
                "--scratch",
                str(scratch),
                "--impact",
                "--verify",
                str(receipt),
                "--full",
            ]
            verified = subprocess.run(command, capture_output=True, timeout=180)
            self.assertEqual(verified.returncode, 0, verified.stderr)
            self.assertEqual(verified.stdout, wire)
            manifest = projects[1] / "semaprax.toml"
            manifest.write_text(
                manifest.read_text().replace('acme.a = "^1.0.0"', 'acme.a = "=1.0.0"')
            )
            stale = subprocess.run(command, capture_output=True, timeout=180)
            self.assertNotEqual(stale.returncode, 0)
            self.assertEqual(stale.stdout, b"")
            self.assertIn(b"stale or different receipt", stale.stderr)

            original = manifest.read_text()
            manifest.write_text(original + 'acme.e = "vendor/acme.e.json"\n')
            with self.assertRaisesRegex(ValueError, "invalid dependency inventory"):
                review.generate(Path(SPX), *projects, scratch, impact=True)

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
            impact_doc = json.loads(
                review.generate(compiler, *projects, root, impact=True)
            )
            self.assertEqual(
                impact_doc["schema"], "semaprax.project-dependency-review.v2"
            )
            impact = next(x for x in impact_doc["changes"] if x["kind"] == "impact")
            self.assertEqual(impact["before"], [["acme.vec"]])
            self.assertEqual(impact["after"], [["acme.vec"]])
            self.assertEqual(
                json.loads(review.page(review.encode(impact_doc), None, 8192))[
                    "schema"
                ],
                "semaprax.project-dependency-review-page.v2",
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
