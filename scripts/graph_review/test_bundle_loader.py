"""The embedded verifier archive runs only exact bytes. No solver needed."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
LOADER = (HERE / "bundle_loader.py").read_text(encoding="utf-8")
PROBE = b"""import json
import os
from pathlib import Path
import sys
import regression
import review
import compiler_verify
import verify_contracts
import against

try:
    import unexpected_scratch_module
except ModuleNotFoundError:
    scratch_import = "refused"
else:
    scratch_import = "loaded"
try:
    verify_contracts.generate_batch(Path("unused"), [Path("a"), Path("b")])
except ValueError as error:
    batch = str(error)
else:
    batch = "accepted"
archive = Path(__file__).with_name("verifier.bundle")
before = {p.name: regression.file_digest(p) for p in review._bundle.paths()}
if not against.tool_ids().items() <= before.items():
    raise ValueError("scalar review inventory differs from archive")
info = archive.stat()
data = archive.read_bytes()
archive.write_bytes(data[:-1] + b" ")
os.utime(archive, ns=(info.st_atime_ns, info.st_mtime_ns))
try:
    review._bundle.paths()
    drift = None
except ValueError as error:
    drift = str(error)
print(json.dumps(dict(
    name=__name__, args=sys.argv[1:], ids=before, drift=drift,
    root=str(compiler_verify.ROOT), origin=review.__file__, scratch_import=scratch_import,
    batch=batch,
)))
raise SystemExit(3)
"""


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def pack(modules):
    return b"".join(
        f"{name} {len(data)}\n".encode("ascii") + data for name, data in modules
    )


class BundleLoader(unittest.TestCase):
    def launch(self, data, expected=None, entry="probe.py", planted=None):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory).resolve()
            (work / "verifier.bundle").write_bytes(data)
            for name, text in (planted or {}).items():
                (work / name).write_bytes(text)
            result = subprocess.run(
                [sys.executable, "-I", "-B", "-c", LOADER, "verifier.bundle"]
                + [expected or sha(data), entry, "one", "--two"],
                cwd=work,
                capture_output=True,
                timeout=60,
            )
            return work, result

    def modules(self):
        inventory = (HERE.parents[1] / "src/cli/verify/bundle.rs").read_text()
        names = re.findall(r'"([a-z0-9_]+\.py)"', inventory)
        self.assertIn("bundle_loader.py", names)
        self.assertEqual(len(names), len(set(names)))
        return [(name, (HERE / name).read_bytes()) for name in names]

    def test_imports_and_identities_use_archive_bytes(self):
        modules = [*self.modules(), ("probe.py", PROBE)]
        # A loose file with a bundled name must never be imported.
        planted = {"review.py": b"raise SystemExit(9)\n",
                   "unexpected_scratch_module.py": b"raise SystemExit(10)\n"}
        work, result = self.launch(pack(modules), planted=planted)
        self.assertEqual(result.returncode, 3, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["name"], "__main__")
        self.assertEqual(report["args"], ["one", "--two"])
        self.assertEqual(report["ids"], {name: sha(data) for name, data in modules})
        self.assertEqual(report["root"], str(work))
        self.assertEqual(report["origin"], os.path.join(work, "review.py"))
        self.assertEqual(report["scratch_import"], "refused")
        self.assertEqual(report["batch"], "batch verification requires loose modules")
        # Same length and mtime, but the next inventory refuses the archive.
        self.assertEqual(report["drift"], "verifier archive drift")

    def test_changed_or_malformed_archives_never_run(self):
        ran = b"print('ran')\n"
        good = pack([("probe.py", ran)])
        cases = [
            (good, sha(good + b" "), "probe.py"),
            (good[:-1], None, "probe.py"),
            (good + b"x", None, "probe.py"),
            (good + good, None, "probe.py"),
            (pack([("../probe.py", ran)]), None, "../probe.py"),
            (good, None, "absent.py"),
        ]
        for data, expected, entry in cases:
            with self.subTest(data=data, entry=entry):
                _, result = self.launch(data, expected, entry)
                self.assertEqual((result.returncode, result.stdout), (2, b""))
                self.assertIn(b"Verifier archive refused.", result.stderr)

    def test_archive_symlink_is_refused(self):
        data = pack([("probe.py", b"print('ran')\n")])
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            (work / "actual").write_bytes(data)
            try:
                (work / "verifier.bundle").symlink_to(work / "actual")
            except (OSError, NotImplementedError) as error:
                self.skipTest(f"symlinks unavailable: {error}")
            result = subprocess.run(
                [sys.executable, "-I", "-B", "-c", LOADER, "verifier.bundle",
                 sha(data), "probe.py"],
                cwd=work, capture_output=True, timeout=60,
            )
            self.assertEqual((result.returncode, result.stdout), (2, b""))


if __name__ == "__main__":
    unittest.main()
