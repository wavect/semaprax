#!/usr/bin/env python3
"""Opt-in comparison of profiled Project target explanations with real builds.

Needs absolute SPX and TMPDIR. CLANG defaults to /usr/bin/clang. The owned stream
regression runs its own native and Node.js 22+ fixtures with empty stdin.
"""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
CLANG = os.environ.get("CLANG", "/usr/bin/clang")
EXAMPLES = Path(__file__).resolve().parent.parent / "examples"
NATIVE_ONLY = '\n[targets]\nmatrix = ["native64"]\n'


def files(root):
    return {
        str(path.relative_to(root)): path.read_bytes() if path.is_file() else None
        for path in root.rglob("*")
    }


@unittest.skipUnless(
    os.name == "posix"
    and SPX
    and Path(SPX).is_absolute()
    and TMPDIR
    and Path(TMPDIR).is_absolute(),
    "Unix and absolute SPX and TMPDIR required",
)
class ProfileAdmission(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="profile-admission-", dir=TMPDIR)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()

    def project(self, example):
        shutil.copytree(EXAMPLES / example, self.root / "project")
        return self.root / "project"

    def spx(self, *args, status, clang=CLANG):
        out = subprocess.run(
            [SPX, *args],
            cwd=self.root,
            env=dict(os.environ, CLANG=clang),
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=300,
        )
        self.assertEqual(out.returncode, status, (args, out.stdout, out.stderr))
        self.assertEqual(out.stderr, b"", args)
        return out.stdout

    def ask(self, target, *flags, status):
        """One explanation, asked twice without a usable compiler."""
        args = ("check", "project", "--targets", "--target", target, "--explain")
        before = files(self.root)
        first, second = (
            self.spx(*args, *flags, status=status, clang="/nonexistent/clang")
            for _ in range(2)
        )
        self.assertEqual(first, second)
        self.assertEqual(files(self.root), before)
        return json.loads(first)

    def explain(self, target, profile, *flags, status):
        report = self.ask(target, *flags, status=status)
        checked = json.loads(self.spx("check", "project", "--json", status=0))
        self.assertEqual(report["schema"], "semaprax.profile-admission.v1")
        self.assertEqual(report["decision"], "blocked" if status else "admitted")
        self.assertEqual(report["revision"], checked["revision"])
        self.assertEqual(report["target"], "web" if target == "wasm" else target)
        self.assertEqual(report["profile"], profile)
        for name in ("external_tools", "host"):
            value = report[name]
            observed = value["status"] if isinstance(value, dict) else value
            self.assertEqual(observed, "unobserved", name)
        return report

    def build(self, target, status):
        args = ("build", "project", "--target", target, "-o", "out", "--json")
        result = json.loads(self.spx(*args, status=status))
        output = self.root / "out"
        self.assertEqual(output.exists(), status == 0)
        return result, output

    def admitted(self, report, entry):
        self.assertEqual(report["entry"], entry)
        self.assertEqual(report["manifest"], {"admitted": True, "code": None})
        self.assertEqual(report["source"]["status"], "admitted")

    def fixture(self, profile, exports, app, library="", command=""):
        project = self.root / "project"
        src = project / "src"
        src.mkdir(parents=True)
        (src / "app.spx").write_text("module demo.app;\n" + app)
        if library:
            (src / "lib.spx").write_text("module demo.lib;\n" + library)
        (src / "tests.spx").write_text(
            'module demo.tests;\n@id("demo.tests.main") fn main() -> i64 { 0 }\n'
        )
        sources = sorted(str(f.relative_to(project)) for f in src.iterdir())
        (project / "semaprax.toml").write_text(f"""schema = "semaprax.manifest.v1"

[package]
name = "profile-routes"
version = "0.1.0"
profile = "{profile}"

[modules]
entry = "demo.app"
sources = {json.dumps(sources)}
tests = ["demo.tests"]

[exports]
web = {json.dumps(exports)}
{command}""")
        return src

    def format_sources(self):
        for file in sorted((self.root / "project/src").glob("*.spx")):
            self.spx("fmt", str(file.relative_to(self.root)), status=0)

    def verify_first(self, target, report):
        first, _ = self.build(target, 1)
        self.assertEqual(report["decision"], "blocked")
        for key in ("code", "message"):
            self.assertEqual(report["source"][key], first[key])

    def test_web_paths(self):
        app = """use function @id("demo.guarded") from demo.lib as guarded;
use function @id("demo.left") from demo.lib as left;
use function @id("demo.right") from demo.lib as right;
@id("demo.checked") fn checked(input: borrow Slice<u8>) -> usize requires guarded(input) { byte_len(input) }
@id("demo.scalar") fn scalar(value: i64) -> i64 { value }
@id("demo.sum") fn sum(input: borrow Slice<u8>) -> usize { left(input) + right(input) }
@id("demo.main") fn main() -> i64 { 0 }
"""
        library = """@id("demo.guarded") fn guarded(input: borrow Slice<u8>) -> bool {
    match byte_read_le(input, 0usize, 1usize) {
        Option::Some { value } if value == 0usize => true,
        Option::Some { value } => false,
        Option::None {} => false,
    }
}
@id("demo.saved") fn saved(input: borrow Slice<u8>) -> usize {
    let kept = byte_read_le(input, 0usize, 1usize);
    match kept { Option::Some { value } => value, Option::None {} => 0usize, }
}
@id("demo.left") fn left(input: borrow Slice<u8>) -> usize { saved(input) }
@id("demo.right") fn right(input: borrow Slice<u8>) -> usize { saved(input) }
"""
        exports = ["demo.checked", "demo.scalar", "demo.sum"]
        src = self.fixture("useful-data.v1", exports, app, library)
        self.format_sources()
        flags = ("--entry", "demo.sum")
        report = self.ask("web", *flags, status=1)
        self.assertIn("source", report)
        self.verify_first("web", report)
        source = report["source"]
        self.assertEqual(source["first_scope"], "declaration")
        self.assertEqual(source["stage"], "project_admission")
        self.assertEqual(source["coverage"], "observed_declarations")
        ids = [row["id"] for row in source["blockers"]]
        self.assertEqual(set(ids), {"demo.guarded", "demo.saved", "demo.scalar"})
        for row in source["blockers"]:
            file = "app" if row["id"] == "demo.scalar" else "lib"
            self.assertEqual(row["declared"]["file"], f"src/{file}.spx")
            self.assertGreater(row["declared"]["line"], 0)
        routes = source["routes"]
        self.assertTrue(routes["complete"] and routes["reach_complete"])
        self.assertEqual(routes["unreached"], [])
        diamond, contract, other = routes["roots"]
        self.assertTrue(diamond["selected"])
        self.assertFalse(contract["selected"] or other["selected"])
        self.assertEqual(
            diamond["segments"],
            [
                [None, "demo.sum"],
                [0, "demo.left"],
                [0, "demo.right"],
                [1, "demo.saved"],
                [2, "demo.saved"],
            ],
        )
        self.assertEqual(
            contract["segments"], [[None, "demo.checked"], [0, "demo.guarded"]]
        )
        self.assertEqual(other["segments"], [[None, "demo.scalar"]])

        def size(value):
            return len(
                json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode()
            )

        limit = size(report) - size(routes) + 4 - size(source["blockers"][-1])
        small = self.ask("web", *flags, "--max-bytes", str(limit), status=1)
        self.assertLessEqual(size(small), limit)
        self.assertEqual(small["source"]["omitted"], 1)
        self.assertIsNone(small["source"]["routes"])
        self.assertEqual(small["source"]["blockers"], source["blockers"][:-1])
        partial = self.ask(
            "web", *flags, "--max-bytes", str(size(report) - 1), status=1
        )
        self.assertFalse(partial["source"]["routes"]["complete"])
        self.assertEqual(partial["source"]["routes"]["roots"][0], diamond)

        # Replay the first-error strategy, fixing exactly one declaration per round.
        fixes = {
            "demo.guarded": (
                "lib",
                " if value == 0usize => true,\n        Option::Some { value } => false",
                " => value == 0usize",
            ),
            "demo.saved": (
                "lib",
                "let kept = byte_read_le(input, 0usize, 1usize);\n    match kept",
                "match byte_read_le(input, 0usize, 1usize)",
            ),
            "demo.scalar": (
                "app",
                "value: i64) -> i64 { value }",
                "value: borrow Slice<u8>) -> i64 { i64_from_usize(byte_len(value)) }",
            ),
        }
        original = {"lib": library, "app": app}
        for index, name in enumerate(ids):
            if index:
                remaining = self.ask("web", *flags, status=1)
                self.verify_first("web", remaining)
                self.assertEqual(
                    [r["id"] for r in remaining["source"]["blockers"]], ids[index:]
                )
            key, before, after = fixes[name]
            self.assertIn(before, original[key])
            original[key] = original[key].replace(before, after)
            (src / f"{key}.spx").write_text(f"module demo.{key};\n" + original[key])
            self.format_sources()
        self.assertEqual(
            self.ask("web", *flags, "--revision", report["revision"], status=1)["code"],
            "SPX-G527",
        )
        self.admitted(
            self.explain("web", "useful-data.v1", *flags, status=0), "demo.sum"
        )
        self.build("web", 0)

    def test_web_cycle(self):
        self.fixture(
            "useful-data.v1",
            ["demo.loop"],
            """
@id("demo.loop") fn repeat(input: borrow Slice<u8>) -> usize { repeat(input) }
@id("demo.main") fn main() -> i64 { 0 }
""",
        )
        self.format_sources()
        report = self.ask("web", status=1)
        self.assertIn("source", report)
        self.verify_first("web", report)
        self.assertIn("cycle", report["source"]["message"])
        self.assertEqual(report["source"]["first_scope"], "profile")
        self.assertIsNone(report["source"]["routes"])

    def native_source(self):
        profile = "language-command-io.owned-data.v1"
        command = """
[command]
function = "demo.command"
input = "argv-utf8+stdin-stream.v1"

[capabilities]
required = ["process.args.read", "process.stderr.write", "process.stdin.read", "process.stdout.write"]
"""
        scratch = """let scratch = bytes_zeroed(3usize);
        if byte_len(bytes_as_slice(scratch)) == 3usize"""
        first = """@id("demo.first") fn first() -> Bytes {
    let values = vec_push<Bytes>(vec_with_capacity<Bytes>(1usize), bytes_zeroed(1usize));
    for own item in vec_into_iter<Bytes>(values) {
        SCRATCH { return item; };
        0
    }
    bytes_zeroed(0usize)
}
""".replace("SCRATCH", scratch)
        app = (
            "permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }\n"
            + first
            + first.replace("first", "second")
            + """
@id("demo.left") fn left() -> i64 { let a = first(); i64_from_usize(byte_len(bytes_as_slice(a))) }
@id("demo.right") fn right() -> i64 { let b = second(); left() + i64_from_usize(byte_len(bytes_as_slice(b))) }
@id("demo.command") fn command() -> i64 uses { process.stdin.read } { let reader = stdin_stream_open(); left() + right() }
@id("demo.main") fn main() -> i64 { 0 }
"""
        )
        return profile, command, scratch, first, app

    def test_native_lexical_exit(self):
        profile, command, scratch, first, app = self.native_source()
        # A local helper transfers its item, while an imported helper
        # consumes it and exhausts its iterator. left() has two callers.
        imported = first.replace("first", "second")
        app = app.replace(imported, "").replace(scratch, "if true")
        # Only the scalar size crosses the module boundary.
        app = 'use function @id("demo.size") from demo.lib as size;\n' + app.replace(
            "let b = second(); left() + i64_from_usize(byte_len(bytes_as_slice(b)))",
            "left() + size()",
        )
        library = (
            imported.replace(scratch, "if false")
            + """
@id("demo.size") fn size() -> i64 { let b = second(); i64_from_usize(byte_len(bytes_as_slice(b))) }
"""
        )
        src = self.fixture(profile, ["demo.command"], app, library, command)
        self.format_sources()
        report = self.explain("native", profile, status=0)
        self.admitted(report, "demo.command")
        graph = self.spx("graph", "project/semaprax.toml", status=0)
        for marker in (b"demo.first", b"demo.second", b"demo.command"):
            self.assertIn(marker, graph)
        _, output = self.build("native", 0)
        # One byte from each left() call, zero from the exhausted helper.
        result = subprocess.run([output], input=b"", capture_output=True, timeout=10)
        self.assertEqual(
            (result.returncode, result.stdout, result.stderr), (2, b"", b"")
        )
        output.unlink()
        self.admitted(self.explain("web", profile, status=0), "demo.command")
        _, package = self.build("web", 0)
        web = subprocess.run(
            ["node", package / "semaprax.command.js"],
            input=b"",
            capture_output=True,
            timeout=10,
        )
        self.assertEqual((web.returncode, web.stdout, web.stderr), (2, b"", b""))
        bad = app.replace("return item;", "let moved = item; return item;")
        (src / "app.spx").write_text("module demo.app;\n" + bad)
        self.format_sources()
        failure = json.loads(self.spx("check", "project", "--json", status=1))
        self.assertEqual(failure["code"], "SPX-O101")

    def test_native_paths(self):
        profile, command, scratch, first, app = self.native_source()
        # main is retained by the linker but is outside the command's calls.
        detached = app.replace("fn main() -> i64 { 0 }", "fn main() -> i64 { right() }")
        detached = detached.replace(
            "stdin_stream_open(); left() + right()", "stdin_stream_open(); left()"
        )
        src = self.fixture(profile, ["demo.command"], detached, command=command)
        self.format_sources()
        outside = self.explain("native", profile, status=1)["source"]["routes"]
        self.assertTrue(outside["reach_complete"])
        self.assertEqual(outside["unreached"], ["demo.second"])
        (src / "app.spx").write_text("module demo.app;\n" + app)
        self.format_sources()
        report = self.explain("native", profile, status=1)
        self.verify_first("native", report)
        source = report["source"]
        self.assertEqual(source["code"], "SPX-B103")
        self.assertEqual(
            [r["id"] for r in source["blockers"]], ["demo.first", "demo.second"]
        )
        self.assertEqual(
            source["routes"]["roots"][0]["segments"],
            [
                [None, "demo.command"],
                [0, "demo.left"],
                [0, "demo.right"],
                [1, "demo.first"],
                [2, "demo.left"],
                [2, "demo.second"],
                [4, "demo.first"],
            ],
        )
        # Each helper always returns its one owned item. Return the same
        # bytes directly to remove both scratch and the early loop exit.
        for count, name in enumerate(("first", "second"), 1):
            app = app.replace(
                first.replace("first", name),
                f'@id("demo.{name}") fn {name}() -> Bytes {{ bytes_zeroed(1usize) }}\n',
            )
            (src / "app.spx").write_text("module demo.app;\n" + app)
            self.format_sources()
            if count == 1:
                remaining = self.explain("native", profile, status=1)
                self.verify_first("native", remaining)
                self.assertEqual(
                    [r["id"] for r in remaining["source"]["blockers"]], ["demo.second"]
                )
        self.admitted(self.explain("native", profile, status=0), "demo.command")
        self.build("native", 0)

    def test_native_command(self):
        self.project("source-command-project")
        entry = "decimal.command.main"
        report = self.explain("native", "source-command.v1", status=0)
        self.admitted(report, entry)
        self.assertEqual(self.ask("native", "--entry", entry, status=0), report)
        for flags, code in (
            (("--entry", "missing.entry"), "SPX-G404"),
            (("--max-bytes", "1"), "SPX-G004"),
        ):
            self.assertEqual(self.ask("native", *flags, status=1)["code"], code)
        _, output = self.build("native", 0)
        self.assertTrue(output.is_file() and os.access(output, os.X_OK))

    def test_web_manifest_refusal_and_repair(self):
        manifest = self.project("json-integer") / "semaprax.toml"
        original = manifest.read_text()
        manifest.write_text(original + NATIVE_ONLY)
        refused = self.explain("web", "useful-data.v1", status=1)
        self.assertEqual(refused["manifest"], {"admitted": False, "code": "SPX-J122"})
        self.assertEqual(self.build("web", 1)[0]["code"], "SPX-J122")

        manifest.write_text(original)
        repaired = self.explain("web", "useful-data.v1", status=0)
        self.admitted(repaired, "json.exact.read_document")
        self.assertNotEqual(repaired["revision"], refused["revision"])
        self.assertEqual(
            self.ask("web", "--revision", refused["revision"], status=1)["code"],
            "SPX-G527",
        )
        self.assertEqual(
            self.ask("wasm", "--revision", repaired["revision"], status=0), repaired
        )
        _, output = self.build("web", 0)
        self.assertTrue((output / "app.wasm").read_bytes().startswith(b"\0asm"))

    def test_profile_without_a_native_emitter(self):
        # `main` is pure. Only the profile refuses this target.
        self.project("ri13-m3-local-http/project")
        report = self.explain("native", "source-local-future.v1", status=1)
        self.assertEqual(report["manifest"], {"admitted": True, "code": None})
        self.assertEqual(report["source"]["status"], "blocked")
        self.assertEqual(report["source"]["code"], "SPX-B116")
        self.assertEqual(self.build("native", 1)[0]["code"], "SPX-B116")


if __name__ == "__main__":
    unittest.main()
