#!/usr/bin/env python3
"""Local publish, install, retry and revocation round trip.

Set SPX to an absolute compiler path and TMPDIR to absolute private scratch.
Credentials are random, exist only in the scratch directory and grant nothing
outside it. No network, signature or hosted service is involved.
"""

import hashlib
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
NODE = shutil.which("node")
SCRIPT = Path(__file__).resolve().with_name("package-publish.py")
PROVIDER = """module vendor.math;
@id("vendor.math.value") fn value()->i64 ensures result == 42 { 42 }
@id("vendor.math.test_value") fn test_value()->i64 { if value() == 42 { 0 } else { 1 } }
@id("vendor.math.main") fn main()->i64 { 0 }
"""
# Each pass copies all of the text built so far.
PREPENDS = PROVIDER + """@id("vendor.math.repeat_length") fn repeat_length(count: i64)->i64 {
    let mut text = "";
    let mut left = count;
    while left > 0 {
        text = string_concat("x", text);
        left = left - 1;
        0
    }
    string_len(text)
}
@id("vendor.math.test_repeat_length") fn test_repeat_length()->i64 { if repeat_length(3) == 3 { 0 } else { 1 } }
"""
APPENDS = PREPENDS.replace('string_concat("x", text)', 'string_concat(text, "x")')
APP = """module consumer.app;
use function @id("vendor.math.value") from vendor.math as value;
@id("consumer.main") fn main()->i64 { value() }
"""
TESTS = """module consumer.tests;
@id("consumer.tests.main") fn main()->i64 { 0 }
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
vendor.math = "^1.0.0"
"""


def inventory(root):
    return {
        str(p.relative_to(root)): p.read_bytes()
        for p in root.rglob("*")
        if p.is_file() and p.name != "lock"
    }


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class PackagePublish(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="package-publish-", dir=TMPDIR)
        self.addCleanup(work.cleanup)
        root = Path(work.name).resolve()
        self.producer, self.consumer = root / "producer", root / "consumer"
        self.producer.mkdir(mode=0o700)
        self.consumer.mkdir(mode=0o700)
        self.store = self.producer / "store"
        self.token = self.credential("vendor.token")
        self.other = self.credential("other.token")
        self.tool(
            "init",
            "--grant", "vendor=" + self.fingerprint(self.token),
            "--grant", "other=" + self.fingerprint(self.other),
        )  # fmt: skip
        self.good = self.source("good.spx", PROVIDER)

    def credential(self, name):
        path = self.producer / name
        path.write_bytes(secrets.token_bytes(32))
        path.chmod(0o600)
        return path

    @staticmethod
    def fingerprint(path):
        return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()

    def spx(self, *args, cwd=None, success=True):
        out = subprocess.run(
            [SPX, *map(str, args)],
            cwd=cwd or self.consumer,
            capture_output=True,
            timeout=300,
        )
        self.assertEqual(out.returncode == 0, success, (args, out.stdout, out.stderr))
        return out

    def source(self, name, text):
        path = self.producer / name
        path.write_text(text)
        self.spx("fmt", path)
        return path

    def tool(self, verb, *args, refuse=None):
        out = subprocess.run(
            [sys.executable, "-IB", SCRIPT, verb, "--store", self.store, *args],
            cwd=self.producer,
            capture_output=True,
            timeout=600,
        )
        if refuse is None:
            self.assertEqual(out.returncode, 0, (verb, args, out.stderr))
            return json.loads(out.stdout)
        self.assertEqual(out.returncode, 1, (verb, args, out.stdout, out.stderr))
        self.assertEqual(out.stdout, b"")
        self.assertIn(refuse.encode(), out.stderr)
        return None

    def publish(
        self, source, version="1.0.0", token=None, package="vendor.math", quality=None, **kw
    ):
        return self.tool(
            "publish", "--compiler", SPX, "--token-file", token or self.token,
            "--package", package, "--version", version, "--source", source,
            *(("--quality-target", quality) if quality else ()), **kw,
        )  # fmt: skip

    def revoke(self, version, token=None, **kw):
        return self.tool(
            "revoke", "--token-file", token or self.token, "--package", "vendor.math",
            "--version", version, "--reason", "fixture withdrawal", **kw,
        )  # fmt: skip

    def snapshot(self, name, **kw):
        return self.tool(
            "snapshot", "--compiler", SPX, "--out", self.producer / name,
            "--issued", "1000", "--expires", "2000", **kw,
        )  # fmt: skip

    def project(self, text, manifest=MANIFEST):
        app = self.consumer / "app"
        (app / "src").mkdir(parents=True)
        (app / "semaprax.toml").write_text(manifest)
        (app / "src/app.spx").write_text(text)
        (app / "src/tests.spx").write_text(TESTS)
        self.spx("fmt", app / "src/app.spx")
        self.spx("fmt", app / "src/tests.spx")

    def install(self, version, out, catalog, pin, success=True):
        self.spx(
            "package", "install", self.consumer / "app", f"vendor.math@{version}", "--out", out,
            "--directory", self.consumer / catalog, "--pin", pin, "--at", "1500",
            success=success,
        )  # fmt: skip
        self.assertEqual((self.consumer / out).exists(), success)

    def test_replaced_credential_and_added_namespace(self):
        first = self.publish(self.good)
        fresh, third = self.credential("fresh.token"), self.credential("third.token")
        replaced = self.tool(
            "grant", "--namespace", "vendor", "--digest", self.fingerprint(fresh),
            "--replaces", self.fingerprint(self.token),
        )  # fmt: skip
        self.assertEqual(replaced["status"], "replaced")
        added = self.tool("grant", "--namespace", "third", "--digest", self.fingerprint(third))
        self.assertEqual(added["status"], "granted")
        held = inventory(self.store)
        self.publish(self.good, version="1.1.0", refuse="does not authorize")
        self.revoke("1.0.0", refuse="does not authorize")
        self.assertEqual(
            self.publish(self.good, token=fresh), {**first, "status": "already-published"}
        )
        self.assertEqual(inventory(self.store), held)
        self.publish(self.good, version="1.1.0", token=fresh)
        extra = self.source("extra.spx", PROVIDER.replace("vendor.math", "third.math"))
        self.publish(extra, package="third.math", token=third)
        receipt = self.snapshot("catalog")
        self.assertEqual((receipt["count"], receipt["revoked"]), (3, 0))

        # The consumer gets one catalog and its pin. All producer state is gone.
        shutil.copytree(self.producer / "catalog", self.consumer / "catalog")
        shutil.rmtree(self.producer)
        self.project(APP)
        for version in ("1.0.0", "1.1.0"):
            self.install(version, version, "catalog", receipt["pin"])
        shutil.rmtree(self.consumer / "catalog")
        for version in ("1.0.0", "1.1.0"):
            self.spx("lock", version, "--verify")
            self.assertEqual(self.spx("run", version).stdout, b"42\n")

    def test_locked_assets(self):
        # The older coordinate is a zero-byte table and startup control.
        tables = {"1.0.0": b"", "1.1.0": b"\x00" * 7 + b"\x80" + bytes(range(256)) + b"\xff"}
        root = self.producer / "assets"
        root.mkdir()
        data = root / "table $(ignored).bin"
        for version, payload in tables.items():
            checksum = "sha256:" + hashlib.sha256(payload).hexdigest()
            (self.producer / "assets.json").write_text(json.dumps({
                "schema": "semaprax.package-assets.v1",
                "assets": [{"name": "weights", "file": data.name,
                            "bytes": len(payload), "sha256": checksum}],
            }))
            flags = ("--compiler", SPX, "--token-file", self.token,
                     "--package", "vendor.math", "--version", version,
                     "--project", self.producer)
            if payload:
                before = inventory(self.store)
                data.write_bytes(b"!" + payload[1:])
                self.tool("publish-assets", *flags, refuse="digest")
                self.assertEqual(inventory(self.store), before)
            data.write_bytes(payload)
            receipt = self.tool("publish-assets", *flags)
            self.assertEqual(receipt["status"], "published")
            subject = self.store / "objects" / (receipt["subject"][7:] + ".json")
            self.assertIn(checksum.replace(":", "_").encode(), subject.read_bytes())
            self.assertNotIn(data.name.encode(), subject.read_bytes())

        pin = self.snapshot("catalog")["pin"]
        shutil.copytree(self.producer / "catalog", self.consumer / "catalog")
        shutil.rmtree(self.producer)
        self.project("""module consumer.app;
use function @id("vendor.math.asset_weights_len") from vendor.math as size;
use function @id("vendor.math.asset_weights_byte") from vendor.math as lookup;
@id("consumer.main")
fn main() -> i64 {
    let count = size();
    let mut total = 0;
    let mut i = 0;
    while i < count {
        total = total + (i + 1) * lookup(i);
        i = i + 1;
        0
    }
    if lookup(-1) == -1 && lookup(count) == -1 { total } else { -1 }
}
""")
        for version in tables:
            self.install(version, version, "catalog", pin)
        shutil.rmtree(self.consumer / "catalog")
        for version, payload in tables.items():
            expected = sum(i * byte for i, byte in enumerate(payload, 1))
            self.spx("lock", version, "--verify")
            for flags in [(), ("--native",)]:
                result = self.spx("run", version, *flags)
                self.assertEqual(result.stdout, f"{expected}\n".encode())
            site = self.consumer / f"web-{version}"
            self.spx("build", version, "--target", "web", "-o", site)
            [subject] = (self.consumer / version / "vendor").rglob("*.json")
            print(version, "source asset", len(payload), "subject", subject.stat().st_size,
                  "wasm", (site / "app.wasm").stat().st_size, "result", expected, flush=True)
            if os.environ.get("SEMAPRAX_PLAYWRIGHT"):
                subprocess.run([NODE, SCRIPT.with_name("test-package-assets.cjs"), site, str(expected)],
                               check=True, timeout=60)
        # Another complete installation exists, but cannot repair the lock.
        original = subject.read_bytes()
        subject.write_bytes(original.replace(b"sha256_", b"sha257_", 1))
        self.assertIn(b"SPX-J123", self.spx("run", version, success=False).stderr)
        subject.unlink()
        self.spx("run", version, success=False)
        self.assertFalse(subject.exists())

    def test_locked_extension_registry(self):
        proposals = str(SCRIPT.parent / "package_proposals")
        sys.path.insert(0, proposals)
        self.addCleanup(sys.path.remove, proposals)
        from extensions import render_registry

        def provider(name, operator, expected):
            return f"""module {name};
@id("{name}.apply") fn apply(value: i64, config: i64) -> i64 {{ value {operator} config }}
@id("{name}.unary") fn unary(value: i64) -> i64 {{ value }}
@id("{name}.test_apply") fn test_apply() -> i64 {{ if apply(2, 3) == {expected} {{ 0 }} else {{ 1 }} }}
@id("{name}.main") fn main() -> i64 {{ 0 }}
"""

        def hook(slot, package, config, export="apply"):
            return {"slot": slot, "package": package, "version": "1.0.0",
                    "id": f"{package}.{export}", "config": config}

        def document(hooks):
            return json.dumps({"schema": "semaprax.extensions.v1", "hooks": hooks})

        def extend(project, selection, out=None, approve=None, refuse=False):
            """Run the CLI once. It may create only an approved output."""
            path = self.consumer / "selection.json"
            path.write_text(selection if isinstance(selection, str) else document(selection))
            root = self.consumer / project
            before, names = inventory(root), {p.name for p in self.consumer.iterdir()}
            result = subprocess.run(
                [sys.executable, "-IB", SCRIPT.with_name("package-extensions.py"),
                 "--compiler", SPX, "--project", root, "--selection", path,
                 *(("--out", self.consumer / out) if out else ()),
                 *(("--approve", approve) if approve else ())],
                cwd=self.consumer, capture_output=True, timeout=600,
            )
            context = (project, selection, result.stdout, result.stderr)
            self.assertEqual(result.returncode, int(refuse), context)
            created = {out} if out and approve and not refuse else set()
            self.assertEqual({p.name for p in self.consumer.iterdir()}, names | created)
            self.assertEqual(inventory(root), before)
            if refuse:
                self.assertEqual(result.stdout, b"", context)
                self.assertIn(b"refused:", result.stderr)
                return None
            return json.loads(result.stdout)

        def adopt(project, hooks, out):
            plan = extend(project, hooks)
            self.assertIs(plan["published"], False)
            self.assertRegex(plan["review"], r"\Asha256:[0-9a-f]{64}\Z")
            self.assertEqual(
                [{key: row[key] for key in hooks[0]} for row in plan["hooks"]] if hooks
                else plan["hooks"], hooks,
            )
            for row in plan["hooks"]:
                report = json.loads(self.spx(
                    "package", "inspect", project, "--provider", row["package"], "--json",
                ).stdout)
                [package] = [p for p in report["packages"] if p["name"] == row["package"]]
                [export] = [e for e in report["exports"] if e["id"] == row["id"]]
                self.assertEqual(row["sha256"], package["subject_digest"])
                self.assertEqual(row["signature"], export["signature"])
                self.assertEqual((row["effects"], row["capabilities"]), ([], []))
            approved = extend(project, hooks, out, plan["review"])
            self.assertEqual(approved, {**plan, "published": True})
            self.spx("lock", out, "--verify")
            return plan

        def check(project, expected):
            self.spx("lock", project, "--verify")
            self.spx("test", project)
            for flags in [(), ("--native",)]:
                result = self.spx("run", project, *flags)
                self.assertEqual(result.stdout, f"{expected}\n".encode(), (project, flags))

        # Publish everything once, then leave the consumer only a pinned catalog.
        self.publish(self.good)
        left = provider("vendor.left", "+", 5)
        for name, text in [("vendor.left", left), ("vendor.right", provider("vendor.right", "*", 6))]:
            self.publish(self.source(name + ".spx", text), package=name)
        other = self.source("other.spx", left.replace("value + config", "config + value"))
        substitute = self.spx("package", "subject", other, "--version", "1.0.0").stdout
        pin = self.snapshot("catalog")["pin"]
        shutil.copytree(self.producer / "catalog", self.consumer / "catalog")
        shutil.rmtree(self.producer)

        self.project("""module consumer.app;
use function @id("app.extensions.dispatch") from app.extensions as dispatch;
use function @id("app.extensions.registered") from app.extensions as registered;
@id("consumer.main") fn main() -> i64 {
    let first = dispatch(1, 10);
    let second = dispatch(2, first);
    let one = if registered(1) { 1000 } else { 0 };
    let two = if registered(2) { 2000 } else { 0 };
    if registered(9) { -1 } else { second + one + two }
}
""", MANIFEST.replace('"src/app.spx", ', '"src/app.spx", "src/extensions.spx", '))
        app = self.consumer / "app"
        placeholder = (Path(proposals) / "extensions.spx").read_bytes()
        self.assertEqual(placeholder, render_registry([]))
        (app / "src/extensions.spx").write_bytes(placeholder)
        (app / "src/tests.spx").write_text("""module consumer.tests;
use function @id("app.extensions.dispatch") from app.extensions as dispatch;
@id("consumer.tests.main") fn main() -> i64 { 0 }
@id("consumer.tests.test_unmatched") fn test_unmatched() -> i64 {
    if dispatch(99, 7) == 7 && dispatch(-1, 7) == 7 { 0 } else { 1 }
}
""")
        self.spx("fmt", app / "src/tests.spx")
        self.install("1.0.0", "math", "catalog", pin)
        for project, package, out in [("math", "vendor.left", "partial"),
                                      ("partial", "vendor.right", "base")]:
            update = ("package", "update", project, package + "@1.0.0", "--out", out,
                      "--directory", self.consumer / "catalog", "--pin", pin, "--at", "1500")
            review = json.loads(self.spx(*update).stdout)["review"]
            self.spx(*update, "--approve", review)
        shutil.rmtree(self.consumer / "catalog")
        check("base", 10)

        # Add, replace and remove hooks, each in a fresh Project.
        add = [hook(1, "vendor.left", 2)]
        both = [*add, hook(2, "vendor.right", 3)]
        swapped = [hook(1, "vendor.right", 3), hook(2, "vendor.left", -(2**63))]
        review = adopt("base", add, "added")["review"]
        check("added", 1012)
        adopt("added", both, "both")
        check("both", 3036)
        graph = json.loads(self.spx("graph", "--joined", "both").stdout)
        self.assertEqual(graph["schema"], "semaprax.joined-project-graph.v1")
        for identity in ("app.extensions.dispatch", "vendor.left.apply", "vendor.right.apply"):
            self.assertIn(f'"{identity}"', json.dumps(graph["graph"]))
        adopt("both", swapped, "swapped")
        check("swapped", 30 - 2**63 + 3000)
        adopt("swapped", [], "removed")
        check("removed", 10)
        self.assertEqual((self.consumer / "removed/src/extensions.spx").read_bytes(), placeholder)
        self.assertEqual(inventory(self.consumer / "removed"), inventory(self.consumer / "base"))

        # Each refusal is one change away from the selection accepted above.
        entry = add[0]
        for name, selection in {
            "duplicate slot": [entry, hook(1, "vendor.right", 3)],
            "unsorted slots": both[::-1],
            "duplicate export": [entry, {**entry, "slot": 2}],
            "zero slot": [{**entry, "slot": 0}],
            "boolean slot": [{**entry, "slot": True}],
            "wide config": [{**entry, "config": 2**63}],
            "extra field": [{**entry, "grant": "clock.read"}],
            "source injection": [{**entry, "id": 'vendor.left.apply") from x'}],
            "too many hooks": [{**entry, "slot": n, "id": f"vendor.left.f{n}"} for n in range(1, 18)],
            "duplicate key": document(add).replace('"slot": 1', '"slot": 1, "slot": 1'),
            "schema": document(add).replace("extensions.v1", "extensions.v2"),
            "version": [{**entry, "version": "1.0.1"}],
            "missing package": [hook(1, "vendor.absent", 2)],
            "missing export": [hook(1, "vendor.left", 2, "absent")],
            "wrong signature": [hook(1, "vendor.left", 2, "unary")],
            "no parameters": [hook(1, "vendor.math", 2, "value")],
        }.items():
            with self.subTest(refused=name):
                extend("base", selection, refuse=True)
        extend("base", add, "denied", refuse=True)
        extend("base", [{**entry, "config": 3}], "denied", review, refuse=True)
        extend("added", add, "added", review, refuse=True)

        # A review does not survive a changed, correctly relocked Project.
        shutil.copytree(self.consumer / "base", self.consumer / "drifted")
        plan = extend("drifted", add)
        source = self.consumer / "drifted/src/app.spx"
        source.write_text(source.read_text() + '\n@id("consumer.extra") fn extra() -> i64 { 1 }\n')
        self.spx("fmt", source)
        self.spx("lock", "drifted", "--write")
        self.assertNotEqual(extend("drifted", add)["review"], plan["review"])
        extend("drifted", add, "denied", plan["review"], refuse=True)

        # A hand-edited registry is not overwritten, even with a current lock.
        shutil.copytree(self.consumer / "added", self.consumer / "edited")
        source = self.consumer / "edited/src/extensions.spx"
        source.write_text(source.read_text() + '\n@id("app.extensions.extra") fn extra() -> i64 { 1 }\n')
        self.spx("fmt", source)
        self.spx("lock", "edited", "--write")
        extend("edited", both, refuse=True)

        # Valid bytes for the same coordinate are still stale against the lock.
        shutil.copytree(self.consumer / "base", self.consumer / "stale")
        plan = extend("stale", add)
        [subject] = [p for p in (self.consumer / "stale/vendor").rglob("*.json")
                     if b"vendor.left" in p.read_bytes()]
        original = subject.read_bytes()
        self.assertNotEqual(original, substitute)
        subject.write_bytes(substitute)
        self.assertIn(b"SPX-J123", self.spx("lock", "stale", "--verify", success=False).stderr)
        extend("stale", add, "denied", plan["review"], refuse=True)
        subject.write_bytes(original)
        self.assertEqual(extend("stale", add), plan)

        # Control: the same dispatch written by hand over the same subjects.
        shutil.copytree(self.consumer / "both", self.consumer / "manual")
        manual = self.consumer / "manual"
        (manual / "src/extensions.spx").write_text("""module app.extensions;
use function @id("vendor.left.apply") from vendor.left as add;
use function @id("vendor.right.apply") from vendor.right as scale;
@id("app.extensions.dispatch") fn dispatch(slot: i64, value: i64) -> i64 {
    if slot == 1 { add(value, 2) } else { if slot == 2 { scale(value, 3) } else { value } }
}
@id("app.extensions.registered") fn registered(slot: i64) -> bool { slot == 1 || slot == 2 }
""")
        self.spx("fmt", manual)
        self.spx("lock", "manual", "--write")
        check("manual", 3036)
        for name in ("both", "manual"):
            site, binary = self.consumer / f"web-{name}", self.consumer / f"native-{name}"
            self.spx("build", name, "--target", "web", "-o", site)
            self.spx("build", name, "--target", "native", "-o", binary)
            print("registry", name,
                  "source", (self.consumer / name / "src/extensions.spx").stat().st_size,
                  "wasm", (site / "app.wasm").stat().st_size,
                  "native", binary.stat().st_size, flush=True)
            if os.environ.get("SEMAPRAX_PLAYWRIGHT"):
                subprocess.run([NODE, SCRIPT.with_name("test-package-assets.cjs"), site, "3036"],
                               check=True, timeout=60)

    def test_native_table_projection(self):
        # A balanced 32-word table used to exhaust the native target sink
        # while rebuilding a package. Exercise every byte, including high bits.
        def tree(start, count):
            if count == 1:
                return str(int.from_bytes(bytes(range(8*start, 8*start+8)), "little", signed=True))
            half = count // 2
            left, right = tree(start, half), tree(start+half, half)
            return f"if word < {start+half} {{ {left} }} else {{ {right} }}"

        table = self.source("table.spx", """module vendor.math;
@id("vendor.math.asset_weights_len")
fn asset_weights_len() -> i64 { 256 }
@id("vendor.math.asset_weights_words_0")
fn asset_weights_words_0(word: i64) -> i64 { TREE }
@id("vendor.math.asset_weights_byte")
fn asset_weights_byte(index: i64) -> i64 {
    if index < 0 || index >= 256 { -1 } else {
        let word = index / 8;
        let bits = asset_weights_words_0(word);
        i64_bit_and(i64_ushr(bits, index % 8 * 8), 255)
    }
}
@id("vendor.math.test_asset_weights")
fn test_asset_weights() -> i64 {
    if asset_weights_len() == 256 && asset_weights_byte(-1) == -1 &&
        asset_weights_byte(256) == -1 && asset_weights_byte(0) == 0 &&
        asset_weights_byte(255) == 255 { 0 } else { 1 }
}
@id("vendor.math.main") fn main() -> i64 { 0 }
""".replace("TREE", tree(0, 32)))
        self.assertEqual(self.publish(table)["status"], "published")
        pin = self.snapshot("catalog")["pin"]
        shutil.copytree(self.producer / "catalog", self.consumer / "catalog")
        self.project("""module consumer.app;
use function @id("vendor.math.asset_weights_byte") from vendor.math as lookup;
@id("consumer.main")
fn main() -> i64 {
    let mut i = 0;
    while i < 256 && lookup(i) == i {
        i = i + 1;
        0
    }
    if lookup(-1) == -1 && lookup(256) == -1 { i } else { -1 }
}
""")
        self.install("1.0.0", "installed", "catalog", pin)
        self.spx("lock", "installed", "--verify")
        for flags in [(), ("--native",)]:
            self.assertEqual(self.spx("run", "installed", *flags).stdout, b"256\n")
        self.spx("build", "installed", "--target", "web", "-o", "site")
        if os.environ.get("SEMAPRAX_PLAYWRIGHT"):
            subprocess.run(
                [NODE, SCRIPT.with_name("test-package-assets.cjs"), self.consumer / "site", "256"],
                check=True, timeout=60,
            )

    def test_quality_reports_the_same_checked_sites_without_running_tests(self):
        def inspect(path, target, human=False):
            args = [sys.executable, "-IB", SCRIPT, "quality", "--compiler", SPX,
                    "--source", path, "--target", target]
            if not human:
                args.append("--json")
            out = subprocess.run(args, cwd=self.producer, capture_output=True, timeout=300)
            self.assertEqual(out.returncode, 0, out.stderr)
            return out.stdout

        # A failing package test must not make static inspection fail.
        raw = PREPENDS.replace("if value() == 42", "if value() == 41")
        path = self.producer / "unformatted.spx"
        path.write_text(raw)
        before = inventory(self.store)
        first = inspect(path, "native")
        self.assertEqual(first, inspect(path, "native"))
        report = json.loads(first)
        self.assertEqual(report["decision"], "warn")
        self.assertEqual(report["source_sha256"], self.fingerprint(path))
        [warning] = report["warnings"]
        self.assertEqual(warning["function"], "vendor.math.repeat_length")
        start, end = (warning["location"][key] for key in ("start", "end"))
        self.assertEqual(path.read_bytes()[start:end], b'string_concat("x", text)')
        self.assertIn(b"possible growing copy", inspect(path, "native", human=True))
        path.write_text(APPENDS)
        linear = json.loads(inspect(path, "native"))
        self.assertEqual((linear["decision"], linear["warnings"]), ("pass", []))
        path.write_text(APPENDS.replace('string_concat(text, "x")', 'string_concat("x", "y")'))
        fixed = json.loads(inspect(path, "wasm"))
        self.assertEqual((fixed["decision"], fixed["warnings"]), ("pass", []))
        path.write_text("module vendor.math; fn main() -> i64 { 0 }")
        missing = json.loads(inspect(path, "native"))
        self.assertEqual(missing["decision"], "unavailable")
        self.assertEqual(inventory(self.store), before)

    def test_quality_groups_emitter_refusals_and_traces_export_calls(self):
        path = self.producer / "blocked.spx"
        path.write_text("""module vendor.math;
@id("vendor.one") fn one(n: i64) -> i64 yields i64 -> i64 {
    let v = yield n;
    v
}
@id("vendor.two") fn two(n: i64) -> i64 yields i64 -> i64 {
    let v = yield n;
    v
}
@id("vendor.helper") fn helper(n: i64) -> i64 { one(n) + two(n) }
@id("vendor.value") fn value() -> i64 { helper(1) }
@id("vendor.main") fn main() -> i64 { value() }
""")
        for target, code in [("native", "SPX-B116"), ("wasm", "SPX-W126")]:
            result = self.spx("package", "quality", path, "--target", target, "--json")
            report = json.loads(result.stdout)
            self.assertEqual(report["target"], target)
            self.assertEqual(report["decision"], "refuse")
            self.assertEqual(report["groups"], {code: 2})
            self.assertIn(["vendor.value", "vendor.helper", "vendor.one"], report["first_blockers"])
            self.assertEqual({row["id"] for row in report["blockers"]}, {"vendor.one", "vendor.two"})
            self.assertTrue(all(row["location"]["line"] > 0 for row in report["blockers"]))

    def test_quality_check_refuses_then_publishes_a_corrected_package(self):
        prepends = self.source("prepends.spx", PREPENDS)
        # No consumer needs the text, so compute its length without copying.
        direct = PREPENDS[:PREPENDS.index("    let mut text")] + (
            "    if count > 0 { count } else { 0 }\n}\n"
        ) + PREPENDS[PREPENDS.index('@id("vendor.math.test_repeat_length")'):]
        counted = self.source("counted.spx", direct)
        empty = inventory(self.store)
        self.publish(prepends, quality="native", refuse="package quality")
        self.assertEqual(inventory(self.store), empty)

        # The check is opt-in, and a published release does not bypass it.
        self.assertEqual(self.publish(prepends)["status"], "published")
        held = inventory(self.store)
        self.publish(prepends, quality="native", refuse="package quality")
        self.assertEqual(inventory(self.store), held)

        corrected = self.publish(counted, version="1.1.0", quality="native")
        self.assertEqual(corrected["status"], "published")
        pin = self.snapshot("catalog")["pin"]
        shutil.copytree(self.producer / "catalog", self.consumer / "catalog")
        shutil.rmtree(self.producer)
        self.project(
            APP.replace("vendor.math.value", "vendor.math.repeat_length")
            .replace("as value;", "as repeat_length;")
            .replace("value()", "repeat_length(3)")
        )
        self.install("1.1.0", "installed", "catalog", pin)
        self.spx("lock", "installed", "--verify")
        self.assertEqual(self.spx("run", "installed").stdout, b"3\n")

    @unittest.skipUnless(NODE, "Node required")
    def test_scalar_consumer_runs_a_local_string_builder_on_all_engines(self):
        # string_len counts UTF-8 bytes, so three passes of "é" give six.
        text = APPENDS.replace('"x"', '"é"').replace(
            "repeat_length(3) == 3", "repeat_length(3) == 6"
        )
        builder = self.source("builder.spx", text)
        self.assertEqual(self.publish(builder)["status"], "published")
        newer = self.spx("package", "subject", builder, "--version", "1.0.1").stdout
        pin = self.snapshot("catalog")["pin"]
        shutil.copytree(self.producer / "catalog", self.consumer / "catalog")
        shutil.rmtree(self.producer)
        self.project(
            APP.replace("vendor.math.value", "vendor.math.repeat_length")
            .replace("as value;", "as repeat_length;")
            .replace("value()", "repeat_length(3)")
        )
        self.install("1.0.0", "installed", "catalog", pin)
        shutil.rmtree(self.consumer / "catalog")
        lock = self.consumer / "installed/semaprax.lock"
        locked = lock.read_bytes()
        self.spx("lock", "installed", "--verify")

        self.assertEqual(self.spx("run", "installed").stdout, b"6\n")
        self.assertEqual(self.spx("run", "installed", "--native").stdout, b"6\n")
        self.spx("build", "installed", "--target", "web", "-o", "site")
        descriptor = json.loads(
            (self.consumer / "site/semaprax.scalar-exports.json").read_bytes()
        )
        [function] = descriptor["scalar_abi"]["functions"]
        self.assertEqual(
            (function["stable_id"], function["parameters"], function["result"]),
            ("consumer.main", [], "i64"),
        )
        # Repeated calls on one instance must not depend on earlier text.
        probe = self.consumer / "probe.mjs"
        probe.write_text("""import { readFileSync } from "node:fs";
import { instantiateBytes } from "./site/semaprax.bindings.js";
const api = await instantiateBytes(readFileSync("site/app.wasm"));
for (let call = 0; call < 3; call += 1) {
  const result = api.call("consumer.main");
  if (!result.ok) throw Error("Wasm call failed");
  console.log(String(result.value));
}
""")
        out = subprocess.run(
            [NODE, probe], cwd=self.consumer, capture_output=True, timeout=60
        )
        self.assertEqual(out.returncode, 0, out.stderr)
        self.assertEqual(out.stdout, b"6\n6\n6\n")

        # A valid subject for another version is stale against the lock.
        [subject] = (self.consumer / "installed/vendor").rglob("*.json")
        original = subject.read_bytes()
        subject.write_bytes(newer)
        stale = self.spx("lock", "installed", "--verify", success=False)
        self.assertIn(b"SPX-J123", stale.stderr)
        # Build does not read the lock, but it replays the subject's digest.
        changed = original.replace(b"repeat_length", b"repeat_longer")
        self.assertNotEqual(changed, original)
        subject.write_bytes(changed)
        denied = self.spx(
            "build", "installed", "--target", "web", "-o", "denied", success=False
        )
        self.assertIn(b"SPX-J123", denied.stderr)
        self.assertFalse((self.consumer / "denied").exists())
        subject.write_bytes(original)
        self.spx("lock", "installed", "--verify")
        self.assertEqual(lock.read_bytes(), locked)

    @unittest.skipUnless(NODE, "Node required")
    def test_local_string_builder_releases_owners_before_the_next_web_call(self):
        manifest = MANIFEST.split("\n[dependencies]")[0].replace(
            'web = ["consumer.main"]', 'web = ["consumer.build", "consumer.main"]'
        )
        # The 1 KiB UTF-8 literal reaches the 16 MiB text limit in 16,384
        # iterations. Division fails while the accumulator is still live.
        source = """module consumer.app;
@id("consumer.build") fn build(n: i64, divisor: i64) -> i64 {
    let mut text = "";
    let mut left = n;
    while left > 0 {
        text = string_concat(text, "PIECE");
        left = left - 1;
        0
    }
    string_len(text) / divisor
}
@id("consumer.main") fn main() -> i64 { build(3, 1) }
""".replace("PIECE", "é" * 512)
        self.project(source, manifest)
        self.spx("check", "app")
        self.assertEqual(self.spx("run", "app").stdout, b"3072\n")
        self.spx("build", "app", "--target", "web", "-o", "site")
        declarations = (self.consumer / "site/semaprax.bindings.d.ts").read_text()
        self.assertIn('domain_id: "semaprax.runtime.v1"', declarations)
        self.assertIn('domain_id: "semaprax.allocation.v1"', declarations)
        probe = self.consumer / "exercise.mjs"
        probe.write_text("""import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { instantiateBytes } from "./site/semaprax.bindings.js";
const bytes = readFileSync("site/app.wasm");
const module = new WebAssembly.Module(bytes);
for (const {name} of WebAssembly.Module.imports(module)) {
  assert(!/^spx_string_(new|eq|clone|len|concat)$/.test(name), name);
}
const api = await instantiateBytes(bytes);
const invoke = (n, d) => api.call("consumer.build", n, d);
const failure = (domain_id, code) => ({
  ok: false, status: {schema: "semaprax.status.v1", domain_id, code}
});
for (let i = 0; i < 128; i++) {
  assert.deepEqual(invoke(3n, 0n), failure("semaprax.arithmetic.v1", 4));
  assert.deepEqual(invoke(3n, 1n), {ok: true, value: 3072n});
}
assert.deepEqual(invoke(16384n, 1n), {ok: true, value: 16777216n});
assert.deepEqual(invoke(16385n, 1n), failure("semaprax.runtime.v1", 3));
assert.deepEqual(invoke(1n, 1n), {ok: true, value: 1024n});
""")
        out = subprocess.run(
            [NODE, probe], cwd=self.consumer, capture_output=True, timeout=60
        )
        self.assertEqual(out.returncode, 0, out.stderr)

    def test_text_still_cannot_cross_the_scalar_export_boundary(self):
        for name, function, code in [
            ("owner", 'fn leak() -> string { let s = "x"; s }', "SPX-W115"),
            ("parameter", 'fn leak(s: string) -> i64 { string_len(s) }', "SPX-W115"),
            ("borrow", 'fn leak(s: borrow str) -> i64 { 0 }', "SPX-W115"),
        ]:
            path = self.source(name + ".spx", f"""module vendor.refusal;
@id("refusal.leak") {function}
@id("refusal.main") fn main() -> i64 {{ 0 }}
""")
            result = self.spx(
                "build", path, "--target", "web", "--export", "refusal.leak", "-o", name,
                success=False,
            )
            self.assertIn(code.encode(), result.stderr)
            self.assertIn(b"no text crosses", result.stderr)
            self.assertFalse((self.consumer / name).exists())

        effect = self.source("effect.spx", """module vendor.refusal;
permit { process.stdout.write }
@id("refusal.leak") fn leak() -> i64 uses { process.stdout.write } {
    let text = "secret";
    print(text);
    0
}
@id("refusal.main") fn main() -> i64 { 0 }
""")
        denied = self.spx(
            "build", effect, "--target", "web", "--export", "refusal.leak", "-o", "effect",
            success=False,
        )
        self.assertIn(b"SPX-W116", denied.stderr)
        self.assertIn(b"process.stdout.write", denied.stderr)
        self.assertFalse((self.consumer / "effect").exists())

    def test_refusals_leave_the_store_unchanged(self):
        empty = inventory(self.store)
        contract = self.source("contract.spx", PROVIDER.replace("{ 42 }", "{ 41 }"))
        failing = self.source("failing.spx", PROVIDER.replace("{ 0 } else", "{ 7 } else"))
        untested = self.source(
            "untested.spx",
            "\n".join(x for x in PROVIDER.split("\n") if "test_value" not in x),
        )
        invalid = self.producer / "invalid.spx"
        invalid.write_text(PROVIDER.replace("{ 42 }", "{ true }"))
        self.publish(contract, refuse="ensures")
        self.publish(failing, refuse="vendor.math.test_value")
        self.publish(untested, refuse="no `fn test_<name>()`")
        self.publish(invalid, refuse="compiler refused `test package.spx`")
        self.publish(self.good, token=self.other, refuse="does not authorize")
        # A granted name cannot carry a module from another namespace.
        self.publish(
            self.good,
            token=self.other,
            package="other.math",
            refuse="source declares module vendor.math",
        )
        # A shared prefix without a dot is a different namespace.
        self.publish(self.good, package="vendorish.math", refuse="does not authorize")
        self.token.chmod(0o644)
        self.publish(self.good, refuse="mode 0600")
        self.token.chmod(0o600)
        self.snapshot("empty", refuse="unrevoked releases")
        self.assertEqual(inventory(self.store), empty)

    def test_corrupt_metadata_and_linked_store_fail_closed(self):
        self.publish(self.good)
        record = self.store / "releases/vendor.math@1.0.0.json"
        original = record.read_bytes()
        for field, value in [("subject", "sha256:../../outside"), ("version", "9.0.0"), ("namespace", "other")]:
            damaged = json.loads(original)
            damaged[field] = value
            record.write_text(json.dumps(damaged, sort_keys=True, separators=(",", ":")) + "\n")
            self.snapshot("bad-" + field, refuse="release")
            self.assertFalse((self.producer / ("bad-" + field)).exists())
        record.write_bytes(original)
        linked = self.producer / "linked-store"
        linked.symlink_to(self.store, target_is_directory=True)
        out = subprocess.run([sys.executable, "-IB", SCRIPT, "snapshot", "--store", linked,
                              "--compiler", SPX, "--out", self.producer / "linked-output",
                              "--issued", "1000", "--expires", "2000"],
                             cwd=self.producer, capture_output=True, timeout=600)
        self.assertNotEqual(out.returncode, 0)
        self.assertEqual(out.stdout, b"")
        self.assertFalse((self.producer / "linked-output").exists())

    def test_round_trip_retry_and_revocation(self):
        first = self.publish(self.good)
        self.assertEqual(first["status"], "published")
        held = inventory(self.store)
        self.assertEqual(
            self.publish(self.good), {**first, "status": "already-published"}
        )
        changed = self.source("changed.spx", PROVIDER.replace("42", "43"))
        self.publish(changed, refuse="immutable")
        self.assertEqual(inventory(self.store), held)
        # Model a stop after the object write and before the release commit.
        (self.store / "releases/vendor.math@1.0.0.json").unlink()
        self.snapshot("uncommitted", refuse="unrevoked releases")
        self.assertEqual(self.publish(self.good), first)
        self.assertEqual(inventory(self.store), held)
        self.publish(changed, version="1.1.0")

        pin = self.snapshot("catalog-one")["pin"]
        self.revoke("1.0.0", token=self.other, refuse="does not authorize")
        self.assertEqual(self.revoke("1.0.0")["status"], "revoked")
        self.assertEqual(self.revoke("1.0.0")["status"], "already-revoked")
        self.publish(self.good, refuse="is revoked")
        after = self.snapshot("catalog-two")
        self.assertEqual((after["count"], after["revoked"]), (1, 1))

        # The consumer gets the catalogs and pins. All producer state is gone.
        for name in ("catalog-one", "catalog-two"):
            shutil.copytree(self.producer / name, self.consumer / name)
        shutil.rmtree(self.producer)
        self.project(APP)
        self.install("1.0.0", "denied", "catalog-two", after["pin"], success=False)
        self.install("1.0.0", "denied", "catalog-two", pin, success=False)
        self.install("1.1.0", "current", "catalog-two", after["pin"])
        # Documented limit: an older unexpired pin still selects the release.
        self.install("1.0.0", "older", "catalog-one", pin)
        for name in ("catalog-one", "catalog-two"):
            shutil.rmtree(self.consumer / name)
        for name, value in (("current", b"43\n"), ("older", b"42\n")):
            self.spx("lock", name, "--verify")
            self.assertEqual(self.spx("run", name).stdout, value)


if __name__ == "__main__":
    unittest.main()
