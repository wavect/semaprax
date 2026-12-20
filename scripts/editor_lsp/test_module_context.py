import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import module_context as context
import base64
import hashlib
from wire import compact

SOURCES = [b"fn score() {}\n", b"fn main() { compute(); compute(); }\n"]


def fixture():
    report = {
        "functions": [
            {
                "doc": 0,
                "id": "lib.score",
                "name": "score",
                "start": 0,
                "end": 13,
                "name_start": 3,
                "name_end": 8,
            },
            {
                "doc": 1,
                "id": "app.main",
                "name": "main",
                "start": 0,
                "end": len(SOURCES[1]) - 1,
                "name_start": 3,
                "name_end": 7,
            },
        ],
        "calls": [
            {
                "doc": 1,
                "caller": "app.main",
                "target": "lib.score",
                "name": "compute",
                "start": SOURCES[1].index(b"compute"),
                "end": SOURCES[1].index(b"compute") + 7,
            },
            {
                "doc": 1,
                "caller": "app.main",
                "target": "lib.score",
                "name": "compute",
                "start": SOURCES[1].rindex(b"compute"),
                "end": SOURCES[1].rindex(b"compute") + 7,
            },
        ],
        "imports": [
            {"doc": 1, "target": "lib.score", "name": "compute", "start": 12, "end": 19}
        ],
    }
    request = compact({"modules": [s.decode() for s in SOURCES]})
    return report, request


class ModuleContextTests(unittest.TestCase):
    def test_exact_framing_edges_and_budget(self):
        report, request = fixture()
        raw = context.encode(SOURCES, request, report, "lib.score", context.LIMIT)
        schema, binding, sources, nodes, calls, imports = json.loads(raw)
        self.assertEqual(schema, "semaprax.compact-modules-neighborhood.v1")
        self.assertEqual(
            base64.urlsafe_b64decode(binding + "="), hashlib.sha256(request).digest()
        )
        self.assertEqual(sources, [context.digest(s) for s in SOURCES])
        self.assertEqual([row[1] for row in nodes], ["lib.score", "app.main"])
        self.assertEqual([row[:4] for row in calls], [[1, 1, 0, "compute"]] * 2)
        self.assertEqual(imports[0][:3], [1, 0, "compute"])
        self.assertEqual(
            context.encode(SOURCES, request, report, "lib.score", len(raw)), raw
        )
        for budget in (True, 0, len(raw) - 1, context.LIMIT + 1):
            with self.assertRaises(ValueError):
                context.encode(SOURCES, request, report, "lib.score", budget)
        with self.assertRaises(ValueError):
            context.encode(SOURCES, request, report, "missing", context.LIMIT)

    def test_input_validation_and_canonical_request(self):
        sources, request = context.parse(b'{ "modules" : ["a", "b"] }')
        self.assertEqual(sources, [b"a", b"b"])
        self.assertEqual(request, b'{"modules":["a","b"]}')
        for raw in (
            b"{}",
            b'{"modules":["a"]}',
            b'{"modules":["a",1]}',
            b'{"modules":[],"modules":[]}',
            b"\xff",
            b'{"modules":["\\ud800","b"]}',
        ):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                context.parse(raw)

    def test_one_shot_binding_and_refusal(self):
        report, request = fixture()
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            compiler = root / "compiler"
            compiler.write_text("fixture")
            with (
                patch.object(
                    context._resident, "invoke", return_value=(0, b"{}\n")
                ) as invoke,
                patch.object(
                    context.modules, "validate", return_value=report
                ) as validate,
            ):
                output = context.run(
                    compiler, root, request, "lib.score", context.LIMIT
                )
                self.assertTrue(output.endswith(b"\n"))
                self.assertEqual(
                    invoke.call_args.args[0],
                    [str(compiler), "check", "--session-json", "--editor-json"],
                )
                self.assertEqual(invoke.call_args.args[1], request + b"\n")
                self.assertEqual(validate.call_args.args[:2], (SOURCES, request))
            with patch.object(context._resident, "invoke", return_value=(1, b"")):
                with self.assertRaises(ValueError):
                    context.run(compiler, root, request, "lib.score", context.LIMIT)
            with (
                patch.object(context._resident, "invoke", return_value=(0, b"{}\n")),
                patch.object(context.modules, "validate", return_value=None),
            ):
                with self.assertRaises(ValueError):
                    context.run(compiler, root, request, "lib.score", context.LIMIT)


class LiveContext(unittest.TestCase):
    def test_exact_live_cli_budget(self):
        import os
        import subprocess
        import sys

        if not os.environ.get("SPX"):
            self.skipTest("SPX required")
        sources = [
            'module helper;\n@id("lib.score") fn score(x:i64)->i64 { x }\n',
            'module app;\nuse function @id("lib.score") from helper as count;\n@id("entry") fn main()->i64 { count(1)+count(2) }\n',
        ]
        wire = compact({"modules": sources})
        with tempfile.TemporaryDirectory() as root:

            def cli(budget, ident="lib.score"):
                return subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        context.__file__,
                        "--compiler",
                        os.environ["SPX"],
                        "--scratch",
                        root,
                        "--id",
                        ident,
                        "--max-bytes",
                        str(budget),
                    ],
                    input=wire + b"\n",
                    capture_output=True,
                    timeout=30,
                )

            ok = cli(4096)
            self.assertEqual(ok.returncode, 0, ok.stderr)
            data = json.loads(ok.stdout)
            self.assertEqual(data[1], context.digest(wire))
            self.assertEqual([row[3] for row in data[4]], ["count"] * 2)
            self.assertEqual(cli(len(ok.stdout)).stdout, ok.stdout)
            for refused in [cli(len(ok.stdout) - 1), cli(4096, "absent")]:
                self.assertEqual((refused.returncode, refused.stdout), (1, b""))


if __name__ == "__main__":
    unittest.main()
