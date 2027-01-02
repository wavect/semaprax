"""Package accounting checks. Packages and consumers here are fictitious fixtures.

Set SPX to an absolute compiler path to also run a real locked dependency.
"""

import copy
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import package_inventory as tool  # noqa: E402
import test_downstream as fixtures  # noqa: E402

SPX = os.environ.get("SPX", "")
REVISION, TODAY, pin = fixtures.REVISION, fixtures.TODAY, fixtures.pin
# name: (directly required by the application, required packages)
DIAMOND = {"base": (False, []), "left": (True, ["base"]), "right": (True, ["base"])}


def package(name, /, **changes):
    entry = {
        "id": name,
        "origin": "external",
        "consent": {
            "status": "approved",
            "approved_on": "2026-12-01",
            "expires_on": "2027-06-01",
        },
        "kind": "package",
        "name": name,
        "version": "1.0.0",
        "subject_digest": pin(name + " subject"),
        "maintainer": f"{name}-maintainer",
        "license": "MIT",
        "source": {"repository": "https://packages.invalid/source", "revision": REVISION},
        "minimum_compiler": "0.14.0",
        "targets": ["native64"],
        "capabilities": [],
        "docs": "https://packages.invalid/docs",
        "maintenance": {"status": "active", "reviewed_on": "2026-12-20"},
    }
    return entry | changes


def sealed(schema, payload):
    body = json.dumps(payload, sort_keys=True, separators=(",", ":")).encode()
    framed = schema.encode() + b"\0" + len(body).to_bytes(8, "little") + body
    digest = tool.sha256(framed)
    head = f'{{"bytes":{len(body)},"digest":"{digest}","payload":'.encode()
    return head + body + f',"schema":"{schema}"}}\n'.encode(), digest


class Consumer:
    """A fictitious locked project, its inspection and its workload report."""

    def __init__(self, parent, name, closure=None, joined=False, **changes):
        closure = DIAMOND if closure is None else closure
        self.root = parent / name
        (self.root / "vendor").mkdir(parents=True)
        self.sources, subjects = {"semaprax.toml": pin(name)}, []
        for item in closure:
            path = f"vendor/{item}.json"
            document = {
                "schema": "semaprax.offline-semantic-package-subject.v3",
                "digest": pin(item + " subject"),
            }
            self.write(path, json.dumps(document).encode())
            subjects.append(
                {
                    "name": item,
                    "version": "1.0.0",
                    "path": path,
                    "subject_digest": document["digest"],
                    "file_digest": self.sources[path],
                }
            )
        vendored = [row["file_digest"] for row in subjects]
        if joined:
            schema = tool.PROGRAM_LOCK
            payload = {"name": name, "compiler": "0.14.0", "subjects": subjects}
        else:
            schema = tool.PROJECT_LOCK
            paths = [
                f"dependencies/{d[7:39]}/{d[39:]}.spx"
                for d in (row["subject_digest"] for row in subjects)
            ]
            payload = {
                "package": {"name": name},
                "compiler": {"version": "0.14.0"},
                # The bundled module is locked but never installed.
                "dependencies": [
                    {"name": item, "range": "^1.0.0"}
                    for item, (direct, _) in closure.items()
                    if direct
                ]
                + [{"name": "std.list", "range": "^1.0.0"}],
                "source": {"files": [{"path": p} for p in ["src/app.spx", *paths]]},
            }
        data, digest = sealed(schema, payload | {"schema": schema})
        self.write("semaprax.lock", data)
        lock = self.sources["semaprax.lock"]
        self.inspection = {
            "schema": tool.INSPECT,
            "lock_digest": digest,
            "project": name,
            "provider": None,
            "exports": [],
            "private": [],
            "packages": [
                {
                    "name": item,
                    "version": "1.0.0",
                    "subject_digest": pin(item + " subject"),
                    "direct": direct,
                    "range": "^1.0.0" if direct else None,
                    "requires": requires,
                    "ranges": {other: "^1.0.0" for other in requires},
                    "targets": ["native64"],
                    "availability": {"native64": "available", "wasm32": "unavailable"},
                    "interface": {},
                    "capabilities": [],
                    "aliases": [],
                }
                for item, (direct, requires) in closure.items()
            ],
        }
        files = {"external": [pin(name)], "vendored": vendored, "generated": [lock]}
        self.entry = fixtures.external(name, files=files, locks=[lock]) | changes
        self.report = fixtures.report(self.entry) | {"sources": self.sources}

    def write(self, path, data):
        (self.root / path).write_bytes(data)
        self.sources[path] = tool.sha256(data)

    def row(self, name):
        return next(r for r in self.inspection["packages"] if r["name"] == name)


def account(packages, consumers, evidence=None):
    corpus = fixtures.committed()
    corpus["entries"] += [c.entry for c in consumers]
    supplied = consumers if evidence is None else evidence
    return tool.account(
        {"schema": tool.INVENTORY, "packages": packages},
        corpus,
        [c.report for c in consumers],
        {c.entry["id"]: (c.root, c.inspection) for c in supplied},
        TODAY,
        REVISION,
    )


class PackageInventory(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.work = Path(work.name).resolve()
        self.packages = [package(name) for name in DIAMOND]

    def refused(self, code, *args, **kw):
        with self.assertRaises(tool.Refusal) as caught:
            account(*args, **kw)
        message = str(caught.exception)
        self.assertTrue(message.startswith(code), message)
        return message

    def rows(self, result):
        return {row["id"]: row for row in result["packages"]}

    def test_committed_inventory_has_no_packages_or_adoption(self):
        inventory = json.loads((HERE / "package-inventory.json").read_bytes())
        result = tool.account(inventory, fixtures.committed(), [], {}, TODAY)
        self.assertEqual(result["packages"], [])
        self.assertEqual(
            result["independent_maintainers"],
            {"goal": 3, "listed": 0, "used": 0, "remaining": 3},
        )
        self.assertEqual({row["status"] for row in result["consumers"]}, {"blocked"})

    def test_shared_transitive_package_across_independent_consumers(self):
        consumers = [Consumer(self.work, "one"), Consumer(self.work, "two", joined=True)]
        result = account(self.packages, consumers)
        rows = self.rows(result)
        self.assertEqual(
            rows["base"]["independent_consumers"], {"direct": 0, "transitive": 2, "total": 2}
        )
        self.assertEqual(
            rows["left"]["independent_consumers"], {"direct": 2, "transitive": 0, "total": 2}
        )
        self.assertEqual(rows["base"]["last_successful_check"]["revision"], REVISION)
        self.assertEqual(result["independent_maintainers"]["remaining"], 0)
        self.assertEqual(result["transitive_packages_shared_by_independent_consumers"], 1)
        verified = [r for r in result["consumers"] if r["status"] == "verified"]
        self.assertEqual([(r["direct"], r["transitive"]) for r in verified], [(2, 1), (2, 1)])

    def test_adoption_excludes_copies_own_packages_and_other_kinds(self):
        one = Consumer(self.work, "one")
        sibling = Consumer(self.work, "sibling", maintainer="ONE-owner")
        owner = Consumer(self.work, "owner", maintainer="Left-Maintainer")
        copied = Consumer(self.work, "copied")
        # This consumer has no application bytes of its own.
        copied.sources["semaprax.toml"] = pin("one")
        copied.entry["files"]["external"] = [pin("one")]
        packages = [package("base", kind="mirror"), package("left"), package("right")]
        result = account(packages, [one, sibling, owner, copied])
        rows = self.rows(result)
        self.assertEqual(rows["left"]["independent_consumers"]["total"], 1)
        self.assertEqual(rows["right"]["independent_consumers"]["total"], 2)
        self.assertFalse(rows["base"]["counts_toward_adoption"])
        self.assertEqual(result["independent_maintainers"]["used"], 2)
        self.assertEqual(result["transitive_packages_shared_by_independent_consumers"], 0)

    def test_missing_failed_and_unlisted_use_stays_visible(self):
        silent, failed = Consumer(self.work, "silent"), Consumer(self.work, "failed")
        failed.report = fixtures.report(failed.entry, native="failed") | {
            "sources": failed.sources
        }
        known = Consumer(self.work, "known")
        result = account([package("left")], [silent, failed, known], [failed, known])
        rows = {row["id"]: row for row in result["consumers"]}
        self.assertEqual(rows["silent"]["reason"], "no-dependency-evidence")
        self.assertEqual(rows["failed"]["reason"], "workload-unexpected")
        self.assertEqual(rows["base64url"]["reason"], "workload-missing")
        self.assertEqual(rows["known"]["unlisted"], 2)
        # Packages without recorded permission are counted but never named.
        self.assertNotIn('"right"', json.dumps(result))

    def test_inventory_claims_are_checked_against_locked_facts(self):
        consumer = Consumer(self.work, "one")
        for changes in (
            {"capabilities": ["clock.read"]},
            {"minimum_compiler": "0.15.0"},
            {"subject_digest": pin("other bytes")},
            {"targets": ["native64", "wasm32"]},
        ):
            with self.subTest(changes=changes):
                result = account([package("left", **changes)], [consumer])
                row = result["packages"][0]
                self.assertEqual(row["status"], "contradicted")
                self.assertEqual(row["contradicted"], list(changes))
                self.assertIsNone(row["last_successful_check"])
                self.assertEqual(result["independent_maintainers"]["used"], 0)

    def test_changed_project_lock_and_inspection_are_refused(self):
        def subject(c):
            (c.root / "vendor/base.json").write_bytes(b"{}")

        def symlink(c):
            path = c.root / "vendor/base.json"
            path.rename(c.root / "real.json")
            path.symlink_to(c.root / "real.json")

        def unpinned(c):
            c.entry["locks"] = []

        def unmeasured_lock(c):
            c.sources["other.lock"] = c.sources.pop("semaprax.lock")

        def forged_lock(c):
            data = (c.root / "semaprax.lock").read_bytes().replace(b"0.14.0", b"0.99.0")
            old = c.sources["semaprax.lock"]
            c.write("semaprax.lock", data)
            c.entry["files"]["generated"] = c.entry["locks"] = [c.sources["semaprax.lock"]]
            self.assertNotEqual(old, c.sources["semaprax.lock"])

        def not_vendored(c):
            moved = c.entry["files"]["vendored"].pop()
            c.entry["files"]["external"].append(moved)

        def other_lock(c):
            c.inspection["lock_digest"] = pin("other lock")

        def other_project(c):
            c.inspection["project"] = "other"

        def omitted(c):
            c.inspection["packages"].pop()

        def promoted(c):
            c.row("base").update(direct=True, range="^1.0.0")

        def dangling(c):
            c.row("left").update(requires=["absent"], ranges={"absent": "^1.0.0"})

        def unreachable(c):
            for name in ("left", "right"):
                c.row(name).update(requires=[], ranges={})

        for change, code in (
            (subject, "project"),
            (symlink, "project"),
            (unpinned, "lock"),
            (unmeasured_lock, "lock"),
            (forged_lock, "lock"),
            (not_vendored, "subject"),
            (other_lock, "inspection"),
            (other_project, "inspection"),
            (omitted, "inspection"),
            (promoted, "inspection"),
            (dangling, "inspection"),
            (unreachable, "inspection"),
        ):
            with self.subTest(change.__name__):
                consumer = Consumer(self.work / change.__name__, "app")
                account(self.packages, [consumer])
                change(consumer)
                self.assertNotIn(str(self.work), self.refused(code, self.packages, [consumer]))

        joined = Consumer(self.work / "version", "app", joined=True)
        joined.row("base")["version"] = "1.0.1"
        self.refused("inspection", self.packages, [joined])

    def test_withheld_packages_publish_nothing_else(self):
        secret = "/Users/private/secret"
        stale = package("left")
        stale["consent"] = stale["consent"] | {"expires_on": "2027-01-01"}
        pending = {"id": "asked", "origin": "external", "consent": {"status": "pending"}}
        result = account([pending, stale], [Consumer(self.work, "one")])
        self.assertEqual(
            [(r["status"], r["reason"]) for r in result["packages"]],
            [("blocked", "consent-pending"), ("excluded", "consent-stale")],
        )
        self.assertNotIn("left-maintainer", json.dumps(result))
        for changes, code in (
            ({"consent": {"status": "pending"}}, "consent"),
            ({"maintainer": secret}, "fields"),
            ({"maintainer": "wavect"}, "origin"),
            ({"name": "std.list"}, "origin"),
            ({"docs": "https://user:token@packages.invalid/"}, "fields"),
            ({"docs": "http://packages.invalid/"}, "fields"),
            ({"note": secret}, "fields"),
            ({"maintenance": {"status": "active", "reviewed_on": "2027-01-02"}}, "date"),
        ):
            with self.subTest(changes=changes):
                message = self.refused(code, [package("left", **changes)], [])
                self.assertNotIn(secret, message)
        again = copy.deepcopy(package("left")) | {"id": "again"}
        self.refused("duplicate", [package("left"), again], [])

    def test_command_searches_without_changing_totals(self):
        consumer = Consumer(self.work, "one")
        corpus = fixtures.committed()
        corpus["entries"].append(consumer.entry)
        command = [sys.executable, "-IB", str(HERE / "package_inventory.py")]
        for option, value in (
            ("inventory", {"schema": tool.INVENTORY, "packages": self.packages}),
            ("corpus", corpus),
            ("report", consumer.report),
            ("inspect", consumer.inspection),
        ):
            path = self.work / (option + ".json")
            path.write_text(json.dumps(value))
            if option != "inspect":
                command += ["--" + option, str(path)]
        command += ["--consumer", "one", str(consumer.root), str(self.work / "inspect.json")]
        command += ["--as-of", "2027-01-01", "--revision", REVISION, "--find", "LEFT"]
        done = subprocess.run(command, capture_output=True, timeout=60)
        self.assertEqual(done.returncode, 0, done.stderr)
        result = json.loads(done.stdout)
        self.assertEqual([row["id"] for row in result["packages"]], ["left"])
        self.assertEqual(result["omitted_packages"], 2)
        self.assertEqual(result["independent_maintainers"]["used"], 3)
        (consumer.root / "semaprax.lock").write_bytes(b"{}")
        done = subprocess.run(command, capture_output=True, timeout=60)
        self.assertEqual((done.returncode, done.stdout), (2, b""))
        self.assertIn(b"refused: project", done.stderr)


@unittest.skipUnless(SPX and Path(SPX).is_absolute(), "absolute SPX required")
class RealLockedConsumer(unittest.TestCase):
    def spx(self, *args):
        done = subprocess.run(
            [SPX, *map(str, args)], cwd=self.work, capture_output=True, timeout=300
        )
        self.assertEqual(done.returncode, 0, (args, done.stdout, done.stderr))
        return done.stdout

    def catalog(self, name, *subjects):
        out = self.spx(
            "package", "catalog", "--out", name, "--issued", "1000", "--expires", "2000", *subjects
        )
        return ("--directory", name, "--pin", json.loads(out)["pin"], "--at", "1500")

    def project(self, name, manifest, sources):
        (self.work / name / "src").mkdir(parents=True)
        (self.work / name / "semaprax.toml").write_text(manifest)
        for path, source in sources.items():
            (self.work / name / "src" / path).write_text(source)
            self.spx("fmt", self.work / name / "src" / path)

    def test_compiler_lock_inspection_and_workload_join(self):
        """Lock, inspect and run a real transitive package from this checkout."""
        path = HERE.parent / "test-package-project.py"
        spec = importlib.util.spec_from_file_location("package_project_sources", path)
        sources = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(sources)
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.work = Path(temporary.name).resolve()

        def fill(value):
            return value.replace("NAME", "left").replace("STEP", "1").replace("EXPECTED", "41")

        (self.work / "base.spx").write_text(sources.BASE)
        self.spx("fmt", "base.spx")
        base = self.spx("package", "subject", "base.spx", "--version", "1.0.0")
        (self.work / "base.json").write_bytes(base)
        self.project(
            "draft",
            fill(sources.LIBRARY_MANIFEST),
            {"left.spx": fill(sources.LIBRARY), "tests.spx": fill(sources.LIBRARY_TESTS)},
        )
        leaf = self.catalog("leaf", "base.json")
        self.spx("package", "install", "draft", "base@1.0.0", "--out", "left", *leaf)
        left = self.spx("package", "subject", "--project", "left")
        (self.work / "left.json").write_bytes(left)
        both = self.catalog("both", "base.json", "left.json")
        self.project(
            "app",
            sources.APP_MANIFEST,
            {"app.spx": sources.APP_LEFT, "tests.spx": sources.APP_TESTS},
        )
        self.spx("package", "install", "app", "left@1.0.0", "--out", "ready", *both)
        inspected = self.spx("package", "inspect", "ready", "--json", "--max-bytes", "1048576")
        inspection = json.loads(inspected)

        ready, files = self.work / "ready", {}
        pins = {"external": [], "vendored": [], "generated": []}
        for item in sorted(ready.rglob("*")):
            if item.is_file():
                name = item.relative_to(ready).as_posix()
                files[name] = "sha256:" + hashlib.sha256(item.read_bytes()).hexdigest()
                origin = "vendored" if name.startswith("vendor/") else "external"
                pins["generated" if name == "semaprax.lock" else origin].append(files[name])
        manifest = ready / "workload.json"
        manifest.write_text(json.dumps({"name": "live", "expected": 41, "files": files}))
        scratch = self.work / "scratch"
        scratch.mkdir(mode=0o700)
        command = [sys.executable, "-IB", str(HERE / "application_workload.py")]
        command += ["--compiler", SPX, "--revision", REVISION, "--scratch", str(scratch)]
        command += ["--workload", str(manifest), "--execute"]
        made = subprocess.run(command, capture_output=True, timeout=600)
        self.assertEqual(made.returncode, 0, (made.stdout, made.stderr))

        corpus = fixtures.committed()
        corpus["entries"].append(
            fixtures.external("live", expected=41, files=pins, locks=pins["generated"])
        )
        packages = [
            package(row["name"], subject_digest=row["subject_digest"])
            for row in inspection["packages"]
        ]
        inputs = (
            {"schema": tool.INVENTORY, "packages": packages},
            corpus,
            [json.loads(made.stdout)],
            {"live": (ready, inspection)},
            TODAY,
            REVISION,
        )
        result = tool.account(*inputs)
        uses = {row["id"]: row["independent_consumers"] for row in result["packages"]}
        self.assertEqual(
            uses,
            {
                "base": {"direct": 0, "transitive": 1, "total": 1},
                "left": {"direct": 1, "transitive": 0, "total": 1},
            },
        )
        vendored = next(ready.joinpath("vendor").rglob("*.json"))
        vendored.write_bytes(vendored.read_bytes() + b" ")
        with self.assertRaisesRegex(tool.Refusal, "^project: input differs"):
            tool.account(*inputs)


if __name__ == "__main__":
    unittest.main()
