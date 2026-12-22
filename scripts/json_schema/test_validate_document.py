"""Live validation command and fail-closed helper pin checks."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import generate
import validate_document as live
from admission import Refusal


class Pins(unittest.TestCase):
    def test_helper_drift_refuses_before_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            compiler = root / "compiler"
            compiler.touch()

            def compile_fake(schema, executable, work, **kwargs):
                src = work / "app" / "src"
                src.mkdir(parents=True)
                (src.parent / "semaprax.toml").write_bytes(b"manifest")
                (src / "app.spx").write_bytes(b"app")
                (src / "validator.spx").write_bytes(b"validator")
                (src / "exact.spx").write_bytes(b"drift")
                for name in generate.SUPPORT:
                    (src / name).write_bytes((generate.HERE / name).read_bytes())
                return b"validator", {}

            with patch.object(generate, "compile_module", side_effect=compile_fake):
                with self.assertRaises(Refusal) as error:
                    live.validate(b"{}", b"0", compiler, root)
                self.assertEqual(error.exception.code, "dependency-drift")


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler required")
class Integration(unittest.TestCase):
    def test_documents_and_packet(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            schema = root / "schema.json"
            schema.write_text('{"type":"object","required":["a","b"]}')
            args = [
                sys.executable,
                "-I",
                "-B",
                str(Path(live.__file__)),
                "--compiler",
                str(Path(os.environ["SPX"]).resolve()),
                "--scratch",
                str(root),
                "--schema",
                str(schema),
            ]
            for doc, status, keywords in [
                (b'{"a":1,"b":2}', 0, []),
                (b'{"a":1,"b":2}'.ljust(4096), 0, []),
                (b"", 1, ["document"]),
                (b"{", 1, ["document"]),
                (b"{}", 1, ["required", "required"]),
            ]:
                with self.subTest(doc=doc):
                    run = subprocess.run(
                        args, input=doc, capture_output=True, timeout=300
                    )
                    self.assertEqual(run.returncode, status, run.stderr)
                    result = json.loads(run.stdout)
                    self.assertEqual([x["keyword"] for x in result["errors"]], keywords)
            run = subprocess.run(
                args + ["--packet"], input=b"{}", capture_output=True, timeout=300
            )
            self.assertEqual(run.returncode, 1, run.stderr)
            self.assertEqual(json.loads(run.stdout)[0], "spx.diagnostics.1")
            packet = run.stdout
            command = [
                sys.executable,
                "-I",
                "-B",
                generate.__file__,
                "--compiler",
                str(Path(os.environ["SPX"]).resolve()),
                "--scratch",
                str(root),
                "--diagnostics",
                "--table",
            ]
            table = subprocess.check_output(
                command, input=schema.read_bytes(), timeout=90
            )
            metadata = json.loads(table)
            self.assertEqual(metadata[0], "spx.schema.5")
            trusted = generate.unpack(table, metadata[1])
            result = live.diagnostics.expand(packet, trusted, metadata[1], b"{}")
            self.assertEqual(
                [e["schemaPath"] for e in json.loads(result)["errors"]],
                ["/required/0", "/required/1"],
            )
            with self.assertRaises(Refusal):
                live.diagnostics.expand(packet, trusted, metadata[1], b"{}\n")
            run = subprocess.run(
                args + ["--packet"], input=b"0" * 4098, capture_output=True, timeout=20
            )
            self.assertEqual((run.returncode, run.stdout), (2, b""))
            self.assertEqual(json.loads(run.stderr)["error"], "document-size")
            schema.write_bytes(b'{"unknown":true}')
            run = subprocess.run(
                args, input=b'{"private":"invisible"}', capture_output=True, timeout=15
            )
            self.assertEqual((run.returncode, run.stdout), (2, b""))
            self.assertEqual(
                json.loads(run.stderr), {"error": "keyword", "path": "/unknown"}
            )
            self.assertEqual(list(root.iterdir()), [schema])


if __name__ == "__main__":
    unittest.main()
