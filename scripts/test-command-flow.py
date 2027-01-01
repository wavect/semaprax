#!/usr/bin/env python3
"""Opt-in command policy information-flow preflight regression."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
ROOT = Path(__file__).resolve().parent.parent
SECRET = b"sensitive-flow-8392"
CAPS = "fs.read,process.args.read,process.stdout.write"
SOURCE = """module test.policy_files;
permit { fs.read, process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
@id("line.show")
fn show(index: usize) -> bool uses { fs.read, process.args.read, process.stdout.write } {
    let name = arg_utf8(index);
    let owned = file_read_text(name);
    let text = string_as_str(owned);
    let view = str_as_bytes(text);
    stdout_append(view) == byte_len(view)
}
@id("line.run")
fn run() -> bool uses { fs.read, process.args.read, process.stdout.write } {
    show(0usize)
}
@id("main") fn main() -> i64 { 0 }
"""
POLICY = {
    "schema": "semaprax.command-policy.v1",
    "entry": "line.run",
    "files": {"directories": ["data"], "max_reads": 2, "max_bytes": 64},
}


@unittest.skipUnless(
    os.name == "posix"
    and SPX
    and Path(SPX).is_absolute()
    and TMPDIR
    and Path(TMPDIR).is_absolute(),
    "Unix and absolute SPX and TMPDIR required",
)
class CommandFlow(unittest.TestCase):
    def test_denial_release_and_independent_authority(self):
        with tempfile.TemporaryDirectory(prefix="command-flow-", dir=TMPDIR) as tmp:
            root = Path(tmp).resolve()
            (root / "data").mkdir()
            (root / "data/input.txt").write_bytes(SECRET)
            sentinel = root / "data/sentinel.txt"
            sentinel.write_bytes(b"unchanged")
            source, policy = root / "app.spx", root / "policy.json"

            def run(
                text,
                flow=None,
                caps=CAPS,
                stdin=b"",
                args=("data/input.txt",),
                flags=(),
            ):
                source.write_text(text)
                config = dict(POLICY)
                if "fs.read" not in caps.split(","):
                    config.pop("files")
                if flow is not None:
                    config["flow"] = flow
                policy.write_text(json.dumps(config))
                out = subprocess.run(
                    [
                        SPX,
                        "run",
                        "app.spx",
                        "--caps",
                        caps,
                        "--policy",
                        "policy.json",
                        *flags,
                        "--",
                        *args,
                    ],
                    input=stdin,
                    cwd=root,
                    capture_output=True,
                    timeout=60,
                )
                self.assertNotIn(SECRET, out.stderr)
                self.assertEqual(sentinel.read_bytes(), b"unchanged")
                return out

            flow = {"protect": ["fs.read"], "release": []}
            ok = run(SOURCE)
            self.assertEqual((ok.returncode, ok.stdout), (0, SECRET), ok.stderr)
            indirect = SOURCE.replace(
                '@id("line.show")',
                '@id("line.emit") fn emit(view: borrow Slice<u8>) -> usize uses { process.stdout.write } { stdout_append(view) }\n@id("line.show")',
            ).replace(
                "stdout_append(view) == byte_len(view)", "emit(view) == byte_len(view)"
            )
            branch = SOURCE.replace(
                "show(0usize)", "if args_len() > 0usize { show(0usize) } else { true }"
            )
            lazy = SOURCE.replace(
                "show(0usize)", "args_len() == 0usize || show(0usize)"
            )
            callback = SOURCE.replace(
                '@id("line.run")',
                '@id("line.apply") fn apply(f: fn(usize) -> bool, i: usize) -> bool uses { callback.f } { f(i) }\n@id("line.run")',
            ).replace("show(0usize)", "apply(show,0usize)")
            # The entire selected entry is checked before any dispatch,
            # even if it would otherwise publish a prefix before the secret.
            prefix = SOURCE.replace(
                "    let name = arg_utf8(index);",
                "    let marker = [65u8];\n    let sent = stdout_append(array_as_slice(marker));\n    let name = arg_utf8(index);",
            )
            for candidate in (SOURCE, indirect, branch, lazy, callback, prefix):
                denied = run(candidate, flow)
                self.assertEqual(
                    (denied.returncode, denied.stdout), (2, b""), denied.stderr
                )
                self.assertIn(b"flow denied", denied.stderr)

            # A public output strictly before the protected read stays admitted.
            before = SOURCE.replace(
                "    let name = arg_utf8(index);",
                "    let public = [65u8];\n    let public_view = array_as_slice(public);\n    let sent = stdout_append(public_view);\n    let name = arg_utf8(index);",
            ).replace(
                "stdout_append(view) == byte_len(view)",
                "sent == 1usize && byte_len(view) > 0usize",
            )
            out = run(before, flow)
            self.assertEqual((out.returncode, out.stdout), (0, b"A"), out.stderr)

            source.write_text(SOURCE)
            graph = subprocess.run(
                [SPX, "graph", "app.spx"], cwd=root, capture_output=True, timeout=60
            )
            self.assertEqual(graph.returncode, 0, graph.stderr)
            revision = json.loads(graph.stdout)["revision"]
            release = {
                "source": "fs.read",
                "sink": "process.stdout.write",
                "entry": "line.run",
                "revision": revision,
                "review": "ticket-123",
            }
            approved = {"protect": ["fs.read"], "release": [release]}
            out = run(SOURCE, approved)
            self.assertEqual((out.returncode, out.stdout), (0, SECRET), out.stderr)
            for changed in (
                dict(release, revision="sha256:" + "0" * 64),
                dict(release, review=""),
                dict(release, entry="other"),
            ):
                out = run(SOURCE, {"protect": ["fs.read"], "release": [changed]})
                self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
            for invalid in (
                {"protect": [], "release": []},
                {"protect": ["fs.read", "fs.read"], "release": []},
                {"protect": ["fs.read"], "release": [release, release]},
                {"protect": ["fs.read"], "release": [dict(release, sink="*")]},
                {"protect": ["fs.read"], "release": [], "extra": True},
                {"protect": ["fs.read", "process.args.read"], "release": [release]},
            ):
                out = run(SOURCE, invalid)
                self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
            # A release for an old revision and a missing ordinary output
            # grant must both block publication on their own.
            out = run(branch, approved)
            self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
            self.assertIn(b"flow denied", out.stderr)
            out = run(SOURCE, approved, "process.args.read,fs.read")
            self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)

            # The same policy mechanism protects stdin and argument data.
            echo = (ROOT / "tests/fixtures/command-policy/echo.spx").read_text()
            for flags in [(), ("--policy-preview",), ("--native",), ("--wasm",)]:
                blocked = run(
                    echo,
                    {"protect": ["process.stdin.read"], "release": []},
                    "process.stdin.read,process.stdout.write",
                    SECRET,
                    (),
                    flags,
                )
                self.assertEqual(
                    (blocked.returncode, blocked.stdout), (2, b""), blocked.stderr
                )
                self.assertIn(b"flow denied", blocked.stderr)
            # Even a constant stderr marker discloses a private branch decision.
            controlled = SOURCE.replace(
                "process.stdout.write", "process.stderr.write"
            ).replace(
                "stdout_append(view) == byte_len(view)",
                "if byte_len(view) == 0usize { true } else { let marker = [65u8]; stderr_append(array_as_slice(marker)) == 1usize }",
            )
            # Keep the original module permit inventory unique.
            controlled = controlled.replace(
                "process.stdin.read, process.stderr.write }",
                "process.stdin.read, process.stdout.write }",
            )
            blocked = run(controlled, flow, CAPS.replace("stdout", "stderr"))
            self.assertEqual(
                (blocked.returncode, blocked.stdout), (2, b""), blocked.stderr
            )
            self.assertIn(b"flow denied", blocked.stderr)

            # An unsupported loop must not be silently treated as a clean flow.
            loop = SOURCE.replace(
                "show(0usize)",
                "let mut i = 0usize; while i < 1usize { i = i + 1usize; let ok = show(0usize); } true",
            )
            incomplete = run(loop, flow)
            self.assertEqual(
                (incomplete.returncode, incomplete.stdout), (2, b""), incomplete.stderr
            )
            self.assertIn(b"flow incomplete", incomplete.stderr)

            # Value-level mode still follows helpers, branches, lazy operands
            # and callbacks, and releases nothing without a row.
            confined = {"protect": ["fs.read"], "release": [], "confine": []}
            for candidate in (SOURCE, indirect, branch, lazy, callback, prefix, loop):
                denied = run(candidate, confined)
                self.assertEqual(
                    (denied.returncode, denied.stdout), (2, b""), denied.stderr
                )
                self.assertIn(b"flow denied", denied.stderr)
            public = SOURCE.replace(
                "stdout_append(view) == byte_len(view)",
                "let marker = [65u8]; let shown = array_as_slice(marker); stdout_append(shown) == 1usize",
            )
            out = run(public, confined)
            self.assertEqual((out.returncode, out.stdout), (0, b"A"), out.stderr)

            # One reviewed redactor at one site, through the real command.
            redacted = SOURCE.replace(
                '@id("line.show")',
                """@id("line.redact") fn redact(data: borrow Slice<u8>) -> usize {
    byte_len(data)
}
@id("line.show")""",
            ).replace(
                "stdout_append(view) == byte_len(view)",
                "let length = redact(view); let clean = string_from_usize(length); let clean_text = string_as_str(clean); let safe = str_as_bytes(clean_text); let sent = stdout_append(safe); true",
            )
            row = {
                "source": "fs.read",
                "sink": "process.stdout.write",
                "entry": "line.run",
                "revision": "sha256:" + "0" * 64,
                "redactor": "line.redact",
                "redactor_digest": "sha256:" + "0" * 64,
                "site": "pending",
                "review": "ticket-124",
            }
            out = run(redacted, dict(confined, confine=[row]))
            self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
            notes = [
                line.removeprefix("command policy flow: ")
                for line in out.stderr.decode().splitlines()
            ]

            def note(start):
                return next(n for n in notes if n.startswith(start))[len(start) :]

            row["revision"] = note("revision ")
            row["redactor_digest"] = note("redactor line.redact digest ")
            row["site"] = note("site ").split(" sink ")[0]
            approved = dict(confined, confine=[row])
            out = run(redacted, approved)
            self.assertEqual(
                (out.returncode, out.stdout),
                (0, str(len(SECRET)).encode()),
                out.stderr,
            )
            # The row grants no capability and does not cover a raw write.
            out = run(redacted, approved, "process.args.read,fs.read")
            self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
            out = run(
                redacted.replace(
                    "let length = redact(view);",
                    "let leak = stdout_append(view); let length = redact(view);",
                ),
                approved,
            )
            self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
            self.assertIn(b"carries raw input", out.stderr)


if __name__ == "__main__":
    unittest.main()
