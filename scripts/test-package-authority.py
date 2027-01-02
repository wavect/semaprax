#!/usr/bin/env python3
"""Namespace grants, credential replacement and blocked releases in the local store.

These are host checks. A stub stands in for the compiler, so nothing here is
evidence that a package compiles, passes tests or installs. The compiler-backed
round trip is PackagePublish.test_replaced_credential_and_added_namespace in
test-package-publish.py. Credentials are random and exist only in scratch.
"""

import fcntl
import hashlib
import importlib.util
import json
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

SCRIPT = Path(__file__).resolve().with_name("package-publish.py")
SPEC = importlib.util.spec_from_file_location("publisher", SCRIPT)
publisher = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(publisher)


def sha256(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def stub_subject(package, version):
    return json.dumps(
        {"schema": "fixture", "payload": {"package": package, "version": version}}
    ).encode()


def stub_compiler(_compiler, work, *args):
    """Answer only the three commands used by an ordinary publication."""
    if args[0] == "test":
        return b""
    if args[:2] == ("package", "subject"):
        return stub_subject("vendor.math", args[4])
    if args[:2] == ("package", "catalog"):
        data = (work / args[8]).read_bytes()
        payload = json.loads(data)["payload"]
        Path(args[3]).mkdir()
        row = {**payload, "digest": sha256(data)}
        (Path(args[3]) / "index.json").write_text(json.dumps({"packages": [row]}))
        return b"{}"
    raise AssertionError(args)


class PackageAuthority(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="package-authority-")
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()
        self.store = self.root / "store"
        self.old, self.new, self.third = map(self.credential, ("old", "new", "third"))
        self.source = self.root / "math.spx"
        self.source.write_text("module vendor.math;\n")
        self.cli("init", "--grant", "vendor=" + self.fingerprint(self.old))

    def credential(self, name):
        path = self.root / (name + ".token")
        path.write_bytes(secrets.token_bytes(32))
        path.chmod(0o600)
        return path

    @staticmethod
    def fingerprint(path):
        return sha256(path.read_bytes())

    def cli(self, verb, *args, refuse=None):
        out = subprocess.run(
            [sys.executable, "-IB", str(SCRIPT), verb, "--store", str(self.store), *args],
            cwd=self.root, capture_output=True, timeout=60,
        )  # fmt: skip
        if refuse is None:
            self.assertEqual(out.returncode, 0, (verb, args, out.stderr))
            return json.loads(out.stdout)
        self.assertEqual(out.returncode, 1, (verb, args, out.stdout, out.stderr))
        self.assertEqual(out.stdout, b"")
        self.assertIn(refuse.encode(), out.stderr)
        return None

    def grant(self, namespace, token, replaces=None, **kw):
        return self.cli(
            "grant", "--namespace", namespace, "--digest", self.fingerprint(token),
            *(("--replaces", self.fingerprint(replaces)) if replaces else ()), **kw,
        )  # fmt: skip

    def publish(self, token, version="1.0.0"):
        args = SimpleNamespace(
            command="publish", store=self.store, compiler=SCRIPT, token_file=token,
            package="vendor.math", version=version, source=self.source,
            quality_target=None, require_properties=False, require_proof=None,
        )  # fmt: skip
        with mock.patch.object(publisher, "run_compiler", stub_compiler):
            return publisher.publish(args)

    def revocation(self, token):
        return SimpleNamespace(
            store=self.store, token_file=token, package="vendor.math",
            version="1.0.0", reason="fixture withdrawal",
        )  # fmt: skip

    def authority(self):
        return (self.store / "authority.json").read_bytes()

    def inventory(self):
        return {
            str(p.relative_to(self.store)): p.read_bytes()
            for p in self.store.rglob("*")
            if p.is_file() and p.name != "lock"
        }

    def test_added_namespace_keeps_existing_grants(self):
        receipt = self.grant("acme", self.third)
        self.assertEqual(
            (receipt["status"], receipt["namespace"], receipt["digest"]),
            ("granted", "acme", self.fingerprint(self.third)),
        )
        self.assertEqual(
            json.loads(self.authority())["namespaces"],
            {"acme": self.fingerprint(self.third), "vendor": self.fingerprint(self.old)},
        )
        held = self.inventory()
        self.assertEqual(self.grant("acme", self.third)["status"], "already-granted")
        self.grant("vendor.math", self.third, refuse="grants overlap")
        self.grant("std", self.third, refuse="reserved package name")
        self.grant("absent", self.third, replaces=self.old, refuse="no grant to replace")
        self.cli("grant", "--namespace", "beta", "--digest", "sha256:00", refuse="expected sha256")
        self.assertEqual(self.inventory(), held)

    def test_replacement_names_the_current_credential(self):
        held = self.inventory()
        self.grant("vendor", self.new, refuse="already granted")
        self.grant("vendor", self.new, replaces=self.third, refuse="holds another digest")
        self.assertEqual(self.inventory(), held)
        self.assertEqual(self.grant("vendor", self.new, replaces=self.old)["status"], "replaced")
        # A repeated request after a lost reply changes nothing.
        retry = self.grant("vendor", self.new, replaces=self.old)
        self.assertEqual(retry["status"], "already-granted")
        # After another replacement, the delayed first request cannot win.
        self.grant("vendor", self.third, replaces=self.new)
        held = self.inventory()
        self.grant("vendor", self.new, replaces=self.old, refuse="holds another digest")
        self.assertEqual(self.inventory(), held)

    def test_releases_survive_replacement_and_only_the_new_credential_works(self):
        first = self.publish(self.old)
        self.assertEqual(first["status"], "published")
        record = (self.store / "releases/vendor.math@1.0.0.json").read_bytes()
        self.grant("vendor", self.new, replaces=self.old)
        for version in ("1.0.0", "1.0.1"):
            with self.assertRaisesRegex(publisher.Refused, "does not authorize"):
                self.publish(self.old, version)
        with self.assertRaisesRegex(publisher.Refused, "does not authorize"):
            publisher.revoke(self.revocation(self.old))
        self.assertEqual(self.publish(self.new), {**first, "status": "already-published"})
        self.assertEqual(self.publish(self.new, "1.0.1")["status"], "published")
        self.assertEqual((self.store / "releases/vendor.math@1.0.0.json").read_bytes(), record)
        self.assertEqual(publisher.revoke(self.revocation(self.new))["status"], "revoked")

    def test_replacement_during_checks_stops_publication(self):
        replaced = []

        def replace_then_check(*args):
            if args[2] == "test":
                replaced.append(self.grant("vendor", self.new, replaces=self.old))
            return stub_compiler(*args)

        args = SimpleNamespace(
            command="publish", store=self.store, compiler=SCRIPT, token_file=self.old,
            package="vendor.math", version="1.0.0", source=self.source,
            quality_target=None, require_properties=False, require_proof=None,
        )  # fmt: skip
        with mock.patch.object(publisher, "run_compiler", replace_then_check):
            with self.assertRaisesRegex(publisher.Refused, "vendor was replaced"):
                publisher.publish(args)
        self.assertEqual(len(replaced), 1)
        self.assertEqual(set(self.inventory()), {"authority.json"})
        self.assertEqual(self.publish(self.new)["status"], "published")

    def test_replacement_during_project_checks_stops_approved_publication(self):
        project = self.root / "project"
        project.mkdir()
        payload = dict.fromkeys(
            ("capabilities", "targets", "minimum_compiler", "dependencies", "inputs")
        )
        checked = (stub_subject("vendor.math", "1.0.0"), payload, b"")
        args = SimpleNamespace(
            store=self.store, compiler=SCRIPT, token_file=self.old, package="vendor.math",
            version="1.0.0", project=project, require_entry_proof=None, approve=None,
        )  # fmt: skip

        def replace_then_check(*_):
            self.grant("vendor", self.new, replaces=self.old)
            return checked

        with mock.patch.object(publisher, "snapshot_tree", lambda *_: sha256(b"tree")):
            with mock.patch.object(publisher, "checked_project", lambda *_: checked):
                args.approve = publisher.publish_project(args)["review"]
            with mock.patch.object(publisher, "checked_project", replace_then_check):
                with self.assertRaisesRegex(publisher.Refused, "vendor was replaced"):
                    publisher.publish_project(args)
        self.assertEqual(set(self.inventory()), {"authority.json"})

    def test_replacement_before_the_lock_stops_revocation(self):
        self.publish(self.old)
        authorize = publisher.Store.authorize

        def authorize_then_replace(store, *args):
            namespace = authorize(store, *args)
            self.grant("vendor", self.new, replaces=self.old)
            return namespace

        with mock.patch.object(publisher.Store, "authorize", authorize_then_replace):
            with self.assertRaisesRegex(publisher.Refused, "vendor was replaced"):
                publisher.revoke(self.revocation(self.old))
        self.assertEqual(list((self.store / "revocations").iterdir()), [])

    def test_grant_waits_for_the_store_lock(self):
        held = self.authority()
        store = publisher.Store(self.store)
        command = [
            sys.executable, "-IB", str(SCRIPT), "grant", "--store", str(self.store),
            "--namespace", "acme", "--digest", self.fingerprint(self.third),
        ]  # fmt: skip
        with store.locked():
            with open(self.store / "lock", "rb") as probe:
                with self.assertRaises(BlockingIOError):
                    fcntl.flock(probe, fcntl.LOCK_EX | fcntl.LOCK_NB)
            child = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            self.addCleanup(child.communicate)
            self.addCleanup(child.kill)
            with self.assertRaises(subprocess.TimeoutExpired):
                child.wait(timeout=2)
            self.assertEqual(self.authority(), held)
        self.assertEqual(child.wait(timeout=60), 0)
        # A store opened before the change sees the new grant under its next lock.
        with store.locked():
            self.assertIn("acme", store.authority["namespaces"])

    def test_interrupted_replacement_keeps_the_old_authority(self):
        held = self.inventory()
        args = SimpleNamespace(
            store=self.store, namespace="vendor", digest=self.fingerprint(self.new),
            replaces=self.fingerprint(self.old),
        )  # fmt: skip
        with mock.patch.object(publisher.os, "replace", side_effect=OSError("stopped")):
            with self.assertRaisesRegex(OSError, "stopped"):
                publisher.grant(args)
        self.assertEqual(self.inventory(), held)
        self.assertEqual(self.publish(self.old)["status"], "published")

    def place(self, coordinate, direct=(), inputs=()):
        """Write a release and a stub subject that pins the named releases."""

        def names(coordinates):
            return sorted(c.split("@")[0] for c in coordinates)

        package, version = coordinate.split("@")
        rows = [
            dict(
                zip(("package", "version"), pin.split("@")),
                sha256=self.placed[pin][0],
                requires=names(self.placed[pin][1]),
            )
            for pin in sorted(inputs)
        ]
        subject = publisher.encoded({
            "schema": publisher.TRANSITIVE_SUBJECT if inputs else "fixture",
            "payload": {
                "package": package, "version": version, "inputs": rows,
                "dependencies": [{"package": name} for name in names(direct)],
            },
        })  # fmt: skip
        digest = sha256(subject)
        self.placed[coordinate] = (digest, direct)
        (self.store / "objects" / (digest[7:] + ".json")).write_bytes(subject)
        (self.store / "releases" / (coordinate + ".json")).write_bytes(publisher.encoded({
            "schema": publisher.RELEASE, "package": package, "version": version,
            "namespace": package.split(".")[0], "source": sha256(b"source"),
            "subject": digest, "compiler": sha256(b"compiler"),
        }))  # fmt: skip
        return subject

    def test_blocked_selection_is_closed_and_checked(self):
        self.grant("acme", self.third)
        self.placed = {}
        base, left = "vendor.base@1.0.0", "acme.left@1.0.0"
        self.place(base)
        kept = self.place("vendor.base@1.1.0")
        self.place(left, [base], [base])
        self.place("acme.top@1.0.0", [left], [base, left])
        self.cli(
            "revoke", "--token-file", str(self.old), "--package", "vendor.base",
            "--version", "1.0.0", "--reason", "fixture",
        )  # fmt: skip
        held, catalogs = self.inventory(), []

        def catalog(_compiler, work, *args):
            self.assertEqual(args[:2], ("package", "catalog"))
            catalogs.append([(work / name).read_bytes() for name in args[8:]])
            return b"{}"

        args = SimpleNamespace(
            store=self.store, compiler=SCRIPT, out=self.root / "out",
            issued="0", expires="1", exclude_blocked=False,
        )  # fmt: skip
        with mock.patch.object(publisher, "run_compiler", catalog):
            with self.assertRaisesRegex(publisher.Refused, "vendor.base@1.0.0 is revoked"):
                publisher.snapshot(args)
            self.assertEqual(catalogs, [])
            args.exclude_blocked = True
            receipt = publisher.snapshot(args)
            self.assertEqual(catalogs, [[kept]])
            self.assertEqual((receipt["revoked"], receipt["blocked"]), (1, 2))
            self.assertEqual(
                [
                    (r["coordinate"], r["status"], [p["dependency"] for p in r.get("revoked_inputs", [])])
                    for r in receipt["excluded"]
                ],
                [
                    (left, "blocked", ["direct"]),
                    ("acme.top@1.0.0", "blocked", ["transitive"]),
                    (base, "revoked", []),
                ],
            )
            self.assertEqual(self.inventory(), held)

            # This names no revoked input, but left was built with one.
            self.place("acme.mixed@1.0.0", [left], ["vendor.base@1.1.0", left])
            with self.assertRaisesRegex(publisher.Refused, "does not select every input of acme.left"):
                publisher.snapshot(args)
            self.assertEqual(len(catalogs), 1)

    def test_grants_cannot_outgrow_the_readable_record(self):
        held = self.inventory()
        args = SimpleNamespace(
            store=self.store, namespace="acme", digest=self.fingerprint(self.third), replaces=None
        )
        with mock.patch.object(publisher, "MAX_RECORD", len(self.authority())):
            with self.assertRaisesRegex(publisher.Refused, "too many namespace grants"):
                publisher.grant(args)
        self.assertEqual(self.inventory(), held)


if __name__ == "__main__":
    unittest.main()
