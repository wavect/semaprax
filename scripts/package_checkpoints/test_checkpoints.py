"""Checkpoint, claim and scoped Git regression in temporary fixtures only.

Git and claim cases always run. Set SPX to an absolute compiler path to run
the real package cases.
"""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import checkpoints  # noqa: E402
import git_scope  # noqa: E402

SPX = os.environ.get("SPX", "")
PACKAGES = {
    "acme.math": {
        "path": "packages/math",
        "source": "math.spx",
        "version": "1.0.0",
        "dependencies": {"acme.base": "^1.0.0"},
    },
    "acme.base": {
        "path": "packages/math/base",
        "source": "base.spx",
        "version": "1.0.0",
        "dependencies": {},
    },
    "consumer": {"path": "apps/consumer"},
}
MATH = """module acme.math;
@id("acme.math.value") fn value() -> i64 ensures result == 42 { 42 }
@id("acme.math.main") fn main() -> i64 { 0 }
"""
BASE = """module acme.base;
@id("acme.base.value") fn value() -> i64 { 1 }
@id("acme.base.main") fn main() -> i64 { 0 }
"""
APP = """module consumer.app;
use function @id("acme.math.value") from acme.math as provided;
@id("consumer.main") fn main() -> i64 { provided() }
"""
TESTS = """module consumer.tests;
@id("consumer.tests.main") fn main() -> i64 { 0 }
"""
MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]

[dependencies]
acme.math = "^1.0.0"

[dependency-sources]
acme.base = "vendor/acme.base.subject.json"
acme.math = "vendor/acme.math.subject.json"
"""
FILES = {
    "packages/math/math.spx": MATH,
    "packages/math/base/base.spx": BASE,
    "apps/consumer/src/app.spx": APP,
    "apps/consumer/src/tests.spx": TESTS,
    "apps/consumer/semaprax.toml": MANIFEST,
}


class Fixture(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="package-checkpoints-")
        self.addCleanup(work.cleanup)
        top = Path(work.name).resolve()
        self.root, self.store = top / "workspace", top / "store"
        self.root.mkdir()
        self.store.mkdir(mode=0o700)
        self.environment = {
            key: value
            for key, value in os.environ.items()
            if key not in git_scope.REDIRECTS
        } | {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
        config = {
            "schema": "semaprax.package-workspace.v1",
            "packages": PACKAGES,
        }
        self.write("semaprax.packages.json", json.dumps(config))
        for path, text in FILES.items():
            self.write(path, text)
        self.tool("init", "--workspace", self.root)

    def write(self, path, text):
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")

    def tool(self, *args, refuse=None):
        out = subprocess.run(
            [
                sys.executable,
                "-IB",
                HERE / "checkpoints.py",
                "--store",
                self.store,
                *args,
            ],
            cwd=self.root,
            env=self.environment,
            capture_output=True,
            text=True,
            timeout=600,
        )
        if refuse is not None:
            self.assertEqual(out.returncode, 2, (args, out.stdout, out.stderr))
            self.assertEqual(out.stdout, "")
            self.assertIn(f"error[{refuse}]", out.stderr)
            return None
        self.assertEqual(out.returncode, 0, (args, out.stdout, out.stderr))
        return json.loads(out.stdout)

    def claim(self, package, agent):
        row = self.tool("claim", "--package", package, "--agent", agent)
        return row["claim"]


class Claims(Fixture):
    def test_disjoint_and_nested_claims_conflict_only_on_one_package(self):
        math = self.claim("acme.math", "one")
        self.claim("acme.base", "two")
        self.claim("consumer", "two")
        self.tool("claim", "--package", "acme.math", "--agent", "two", refuse="conflict")
        listing = self.tool("claims")
        self.assertTrue(listing["advisory"])
        self.assertEqual(len(listing["claims"]), 3)
        self.assertNotIn(math, json.dumps(listing))
        self.tool("release", "--claim", math)
        self.claim("acme.math", "two")

    def test_renewal_and_expiry(self):
        now = [1000]
        store = checkpoints.Store(self.store, clock=lambda: now[0])
        first = store.claim("acme.math", "one", 60)["claim"]
        now[0] = 1050
        self.assertEqual(store.renew(first, 60)["expires"], 1110)
        now[0] = 1110
        for action in (
            lambda: store.renew(first, 60),
            lambda: store.release(first),
            lambda: store.require_claim(first, "acme.math"),
        ):
            with self.assertRaises(checkpoints.Refusal) as caught:
                action()
            self.assertEqual(caught.exception.code, "expired")
        second = store.claim("acme.math", "two", 60)["claim"]
        store.require_claim(second, "acme.math")
        with self.assertRaises(checkpoints.Refusal) as caught:
            store.renew(first, 60)
        self.assertEqual(caught.exception.code, "missing")
        with self.assertRaises(checkpoints.Refusal) as caught:
            store.require_claim(second, "acme.base")
        self.assertEqual(caught.exception.code, "conflict")


class GitScope(Fixture):
    def setUp(self):
        super().setUp()
        self.git("init", "-q")
        self.git("config", "user.name", "Fixture")
        self.git("config", "user.email", "fixture@example.invalid")
        self.write("packages/math/old.txt", "old\n")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "base")
        self.math = self.claim("acme.math", "one")

    def git(self, *args):
        out = subprocess.run(
            ["git", *args],
            cwd=self.root,
            env=self.environment,
            capture_output=True,
            text=True,
        )
        self.assertEqual(out.returncode, 0, (args, out.stderr))
        return out.stdout

    def stage(self, *extra, **kw):
        args = ("git-stage", "--package", "acme.math", "--claim", self.math)
        return self.tool(*args, *extra, **kw)

    def commit(self, plan, *extra, **kw):
        return self.tool(
            "git-commit",
            "--package",
            "acme.math",
            "--claim",
            self.math,
            "--expect",
            plan,
            "--message",
            "math only",
            *extra,
            **kw,
        )

    def test_commit_cannot_publish_new_working_bytes_or_bypass_hooks(self):
        path = "packages/math/math.spx"
        self.write(path, MATH + "// reviewed\n")
        plan = self.stage("--allow-git-index")
        head = self.git("rev-parse", "HEAD")
        hook = self.root / ".git/hooks/pre-commit"
        hook.write_text("#!/bin/sh\nexit 1\n")
        hook.chmod(0o700)
        self.commit(plan["plan"], "--allow-git-commit", refuse="unsupported")
        self.assertEqual(self.git("rev-parse", "HEAD"), head)
        hook.unlink()
        store = checkpoints.Store(str(self.store))
        git = git_scope.PackageGit(store.workspace, "acme.math")

        def concurrent_edit():
            self.write(path, MATH + "// concurrent\n")
            self.git("add", path)

        with mock.patch.dict(os.environ, self.environment, clear=True), store._work() as work:
            git.commit(True, plan["plan"], "reviewed only", work, concurrent_edit)
        self.assertEqual(self.git("show", "HEAD:" + path), MATH + "// reviewed\n")
        self.assertEqual(self.git("show", ":" + path), MATH + "// concurrent\n")

    def test_concurrent_parent_change_is_never_overwritten(self):
        path = "packages/math/math.spx"
        self.write(path, MATH + "// reviewed\n")
        plan = self.stage("--allow-git-index")
        parent = self.git("rev-parse", "HEAD").strip()
        other = self.git("commit-tree", "HEAD^{tree}", "-p", parent, "-m", "other").strip()
        store = checkpoints.Store(str(self.store))
        git = git_scope.PackageGit(store.workspace, "acme.math")

        def advance():
            self.git("update-ref", "HEAD", other, parent)

        with mock.patch.dict(os.environ, self.environment, clear=True), store._work() as work:
            with self.assertRaises(checkpoints.Refusal):
                git.commit(True, plan["plan"], "reviewed only", work, advance)
        self.assertEqual(self.git("rev-parse", "HEAD").strip(), other)
        self.assertEqual(self.git("show", ":" + path), MATH + "// reviewed\n")

    def test_commit_excludes_nested_and_other_staged_files(self):
        self.write("apps/consumer/src/app.spx", APP + "// other agent\n")
        self.git("add", "apps/consumer/src/app.spx")
        self.write("packages/math/base/base.spx", BASE + "// nested staged\n")
        self.git("add", "packages/math/base/base.spx")
        self.write("packages/math/base/new.txt", "nested untracked\n")
        self.write("packages/math/math.spx", MATH + "// mine\n")
        self.write("packages/math/a *.txt", "literal name\n")
        (self.root / "packages/math/old.txt").unlink()
        mine = ["packages/math/a *.txt", "packages/math/math.spx", "packages/math/old.txt"]
        others = ["apps/consumer/src/app.spx", "packages/math/base/base.spx"]

        before = self.git("ls-files", "-s")
        self.stage(refuse="authority")
        self.assertEqual(self.git("ls-files", "-s"), before)

        plan = self.stage("--allow-git-index")
        self.assertEqual(plan["staged"], mine)
        self.assertEqual([row[1] for row in plan["changes"]], mine)
        self.assertEqual(plan["excluded_staged"], others)
        head = self.git("rev-parse", "HEAD")
        self.commit(plan["plan"], refuse="authority")
        self.commit("sha256:" + "0" * 64, "--allow-git-commit", refuse="stale")
        self.write("packages/math/math.spx", MATH + "// newer\n")
        self.commit(plan["plan"], "--allow-git-commit", refuse="stale")
        self.assertEqual(self.git("rev-parse", "HEAD"), head)
        self.write("packages/math/math.spx", MATH + "// mine\n")

        staged = self.git("ls-files", "-s", "--", *others)
        result = self.commit(plan["plan"], "--allow-git-commit")
        self.assertEqual(result["files"], mine)
        names = self.git("diff", "--name-only", "--no-renames", "-z", "HEAD^", "HEAD")
        self.assertEqual(names.split("\0")[:-1], mine)
        self.assertEqual(self.git("ls-files", "-s", "--", *others), staged)
        left = self.git("diff", "--cached", "--name-only").splitlines()
        self.assertEqual(left, others)
        self.assertEqual(list((self.store / "checkpoints").iterdir()), [])
        self.assertFalse((self.root / ".semaprax-workspace").exists())

    def test_unregistered_nested_package_and_wrong_claim_refuse(self):
        self.write("packages/math/extra/semaprax.toml", MANIFEST)
        self.stage("--allow-git-index", refuse="scope")
        other = self.claim("acme.base", "two")
        self.tool(
            "git-stage",
            "--package",
            "acme.math",
            "--claim",
            other,
            "--allow-git-index",
            refuse="conflict",
        )
        self.assertEqual(self.git("diff", "--cached", "--name-only"), "")


@unittest.skipUnless(SPX and Path(SPX).is_absolute(), "absolute SPX required")
class RealPackages(Fixture):
    def setUp(self):
        super().setUp()
        for path in FILES:
            if path.endswith(".spx"):
                subprocess.run(
                    [SPX, "fmt", self.root / path],
                    check=True,
                    capture_output=True,
                    timeout=120,
                )
        self.claims = {
            name: self.claim(name, agent)
            for name, agent in (
                ("acme.math", "one"),
                ("acme.base", "two"),
                ("consumer", "three"),
            )
        }
        self.base = self.publish("acme.base")
        self.first = self.publish("acme.math", self.base)
        self.tool(
            "pin",
            "--project",
            "consumer",
            "--claim",
            self.claims["consumer"],
            "--compiler",
            SPX,
            "--checkpoint",
            self.first,
        )

    def publish(self, package, *dependencies, refuse=None):
        args = ["publish", "--package", package, "--claim", self.claims[package]]
        for dependency in dependencies:
            args += ["--dependency", dependency]
        result = self.tool(*args, "--compiler", SPX, refuse=refuse)
        return result and result["checkpoint"]

    def edit(self, path, old, new):
        text = (self.root / path).read_text()
        self.assertIn(old, text)
        self.write(path, text.replace(old, new))

    def consumer(self, verb, *args, refuse=None):
        return self.tool(
            verb, "--project", "consumer", "--compiler", SPX, *args, refuse=refuse
        )

    def refresh(self, checkpoint, *args, refuse=None):
        return self.consumer(
            "refresh", "--checkpoint", checkpoint, *args, refuse=refuse
        )

    def apply(self, checkpoint, plan, refuse=None):
        claim = self.claims["consumer"]
        return self.refresh(
            checkpoint, "--apply", plan, "--claim", claim, refuse=refuse
        )

    def inventory(self):
        return {
            path.relative_to(self.root): path.read_bytes()
            for path in self.root.rglob("*")
            if path.is_file()
        }

    def test_consumer_stays_on_checkpoint_while_live_provider_is_broken(self):
        self.assertEqual(self.publish("acme.math", self.base), self.first)
        for path in ("packages/math/math.spx", "packages/math/base/base.spx"):
            self.write(path, "module broken; fn")
        before = self.inventory()
        self.publish("acme.math", self.base, refuse="rejected")
        self.consumer("check")
        self.assertEqual(self.consumer("run")["stdout"], "42\n")
        self.assertEqual(self.refresh(self.first)["candidate"], "checked")
        self.refresh("sha256:" + "0" * 64, refuse="missing")
        status = self.tool("status", "--project", "consumer")
        self.assertEqual(status["pins"][0]["live_source"], "changed")
        self.assertEqual(self.inventory(), before)

        # The ordinary compiler also consumes only the vendored closure.
        out = subprocess.run(
            [SPX, "run", "semaprax.toml"],
            cwd=self.root / "apps/consumer",
            capture_output=True,
            timeout=120,
        )
        self.assertEqual((out.returncode, out.stdout), (0, b"42\n"), out.stderr)

    def test_refresh_reports_transitive_and_contract_changes(self):
        self.edit("packages/math/base/base.spx", "1\n", "2\n")
        second = self.publish("acme.math", self.publish("acme.base"))
        before = self.inventory()
        plan = self.refresh(second)
        self.assertEqual(self.inventory(), before)
        rows = {row["package"]: row for row in plan["changes"]}
        math, base = rows["acme.math"], rows["acme.base"]
        self.assertEqual((math["direct"], math["status"]), (True, "unchanged"))
        self.assertEqual(math["interface"]["verdict"], "unchanged")
        self.assertEqual(math["transitive_changed"], ["acme.base"])
        self.assertEqual((base["direct"], base["status"]), (False, "changed"))
        self.assertTrue(base["source_changed"])
        self.assertEqual(base["interface"]["verdict"], "unchanged")
        self.apply(second, "sha256:" + "0" * 64, refuse="stale")
        self.assertTrue(self.apply(second, plan["plan"])["applied"])
        self.apply(second, plan["plan"], refuse="stale")
        self.assertEqual(self.consumer("run")["stdout"], "42\n")

        self.edit("packages/math/math.spx", "result == 42", "result >= 42")
        third = self.publish("acme.math", self.publish("acme.base"))
        plan = self.refresh(third)
        row = next(r for r in plan["changes"] if r["package"] == "acme.math")
        self.assertEqual(row["interface"]["verdict"], "review")
        self.assertEqual(row["contract_changes"], ["acme.math.value"])

        # A mutated closure is neither used nor overwritten. Deleting the
        # file permits recovery from the exact stored checkpoint.
        vendored = self.root / "apps/consumer/vendor/acme.base.subject.json"
        original = vendored.read_bytes()
        vendored.write_bytes(original + b" ")
        self.consumer("run", refuse="mutated")
        self.apply(third, plan["plan"], refuse="mutated")
        vendored.unlink()
        self.assertTrue(self.apply(third, plan["plan"])["applied"])
        self.consumer("check")

        stored = self.store / "checkpoints" / third[7:] / "0.subject.json"
        stored.chmod(0o600)
        stored.write_bytes(stored.read_bytes() + b" ")
        self.consumer("check", refuse="mutated")


if __name__ == "__main__":
    unittest.main()
