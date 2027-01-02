#!/usr/bin/env python3
"""Opt-in scripted filesystem property interpreter CLI regressions."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
SOURCE = """module demo;
permit { fs.read, fs.write }
@id("demo.run") fn run(take: bool) -> bool uses { fs.read, fs.write } {
    if take {
        let path = [111u8, 117u8, 116u8];
        let data = [65u8];
        let written = file_write_new(array_as_slice(path), 3usize, array_as_slice(data), 1usize);
        let bytes = file_read(array_as_slice(path), 3usize, 1usize);
        written == 1usize && byte_len(bytes_as_slice(bytes)) == 1usize
    } else { true }
}
@id("demo.bad") fn bad(take: bool) -> bool uses { fs.read, fs.write } {
    if take { run(take) && false } else { true }
}
@id("demo.reduce") fn reduce(n: i64) -> bool uses { fs.read, fs.write } {
    if n <= 4 { true } else { bad(true) }
}
@id("demo.main") fn main() -> i64 { 0 }
"""
SCRIPT = [
    {"op": "write", "path": "out", "bytes": [65]},
    {"op": "read", "path": "out", "bytes": [65]},
]


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class PropertyFixtures(unittest.TestCase):
    def test_scripted_effects_failure_and_replay(self):
        with tempfile.TemporaryDirectory(
            prefix="property-fixtures-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, request, receipt = (
                root / name for name in ("input.spx", "request.json", "report.json")
            )
            source.write_text(SOURCE)
            spec = {
                "schema": "semaprax.property-fixtures.v1",
                "function": "demo.run",
                "seed": 42,
                "cases": 8,
                "max_steps": 20000,
                "script": SCRIPT,
            }

            def run(expected, value, *args, no_report=False):
                request.write_text(json.dumps(value))
                out = subprocess.run(
                    [
                        SPX,
                        "properties",
                        str(source),
                        "--fixtures",
                        str(request),
                        *map(str, args),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, expected, (out.stdout, out.stderr))
                if no_report or expected == 2:
                    self.assertEqual(out.stdout, b"")
                    return out.stdout, None
                return out.stdout, json.loads(out.stdout)

            raw, report = run(0, spec, "--strict")
            self.assertEqual(report["schema"], "semaprax.property-fixtures-report.v1")
            self.assertEqual(report["status"], "passed")
            self.assertEqual(report["summary"]["attempted"], 8)
            self.assertEqual(report["summary"]["passed"], 8)
            consumed = [
                row["observed"]["effects"]["consumed"] for row in report["attempts"]
            ]
            self.assertEqual(set(consumed), {0, 2})
            self.assertGreater(consumed.count(2), 1)
            repeated, _ = run(0, spec, "--strict")
            self.assertEqual(repeated, raw)
            # Both generated bool values occur; repeated writes require fresh state.
            self.assertFalse((root / "out").exists())

            bad_spec = dict(spec, function="demo.bad")
            bad_raw, bad = run(1, bad_spec, "--strict")
            self.assertEqual(bad["status"], "failed")
            self.assertIsNotNone(bad["failure"])
            receipt.write_bytes(bad_raw)
            replay, _ = run(1, bad_spec, "--strict", "--verify", receipt)
            self.assertEqual(replay, bad_raw)
            for changed in (
                dict(bad_spec, seed=43),
                dict(bad_spec, max_steps=19999),
                dict(bad_spec, script=SCRIPT[:1]),
            ):
                run(1, changed, "--verify", receipt, no_report=True)
            source.write_text(SOURCE + "\n")
            run(1, bad_spec, "--verify", receipt, no_report=True)
            source.write_text(SOURCE)
            altered = json.loads(bad_raw)
            altered["failure"]["replay"]["arguments"][0]["value"] = "false"
            receipt.write_text(json.dumps(altered))
            run(1, bad_spec, "--verify", receipt, no_report=True)

            # A script may be a prefix, including empty. Taking an unprovided
            # operation or taking a different operation is not a passing case.
            for script, reason in (
                ([], "script_exhausted"),
                (SCRIPT[:1], "script_exhausted"),
                ([SCRIPT[1]], "unexpected_operation"),
            ):
                _, result = run(1, dict(spec, script=script), "--strict")
                self.assertEqual(
                    result["failure"]["replay"]["observed"]["kind"], reason
                )
            _, reduced = run(
                1, dict(spec, function="demo.reduce", cases=11), "--strict"
            )
            failure = reduced["failure"]
            self.assertEqual(failure["reduction"]["result"], "local_minimum")
            self.assertEqual(failure["replay"]["arguments"][0]["value"], "5")
            self.assertEqual(failure["replay"]["observed"]["effects"]["consumed"], 2)
            source.write_text("""module demo;
permit { clock.read }
@id("demo.unsupported") fn unsupported(take: bool) -> bool uses { clock.read } {
    if take { clock_read() >= 0 } else { true }
}
@id("demo.main") fn main() -> i64 { 0 }
""")
            _, unsupported = run(1, dict(spec, function="demo.unsupported"), "--strict")
            self.assertEqual(unsupported["status"], "unsupported")
            source.write_text(SOURCE)
            _, exhausted = run(1, dict(spec, max_steps=1), "--strict")
            self.assertEqual(exhausted["status"], "incomplete")
            # Test a precondition separately from the property's Boolean result.
            source.write_text(
                SOURCE.replace(
                    "if n <= 4 { true } else { bad(true) }", "run(true)"
                ).replace(
                    "fs.write } {\n    run(true)",
                    "fs.write } requires n > 0 {\n    run(true)",
                )
            )
            _, guarded = run(0, dict(spec, function="demo.reduce", cases=2), "--strict")
            self.assertEqual(guarded["summary"]["filtered"], 1)
            self.assertEqual(guarded["summary"]["passed"], 1)
            self.assertEqual(
                guarded["attempts"][0]["observed"]["effects"]["consumed"], 0
            )
            source.write_text(SOURCE)
            for invalid in (
                dict(spec, schema="wrong"),
                dict(spec, function="missing"),
                dict(spec, script=[dict(SCRIPT[0], path="../out")]),
                dict(spec, script=[SCRIPT[0], dict(SCRIPT[1], bytes=[66])]),
                dict(spec, script=[SCRIPT[0], SCRIPT[0]]),
                dict(spec, cases=0),
                dict(spec, max_steps=0),
                dict(spec, unexpected=True),
                dict(spec, script=[{"op": "delete", "path": "out"}]),
                dict(spec, script=[{"op": "write", "path": "out", "bytes": [256]}]),
            ):
                run(2, invalid)
            self.assertEqual(source.read_text(), SOURCE)


if __name__ == "__main__":
    unittest.main()
