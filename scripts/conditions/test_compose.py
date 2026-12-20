import importlib.util
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

spec = importlib.util.spec_from_file_location(
    "compose", Path(__file__).with_name("compose.py")
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class Conditions(unittest.TestCase):
    def test_order_and_refusals(self):
        names = [f"v{i}" for i in range(1024)]
        self.assertEqual(
            m.compose("||", names).replace("(", "").replace(")", "").split(" || "),
            names,
        )
        for leaves in [
            [],
            ["true"] * 1025,
            [0],
            ["true) || (false"],
            ["true //"],
            ["x;"],
            ["true\n"],
            [" "],
        ]:
            with self.assertRaises(ValueError):
                m.compose("&&", leaves)
        with self.assertRaises(ValueError):
            m.module("true", ["x:bool)"])

    @unittest.skipUnless(os.environ.get("SPX"), "set SPX for live checks")
    def test_live_cli(self):
        for xs, status in [(["a || b", "n > 0"], 0), (["a", "n"], 2), (["unknown"], 2)]:
            p = subprocess.run(
                [
                    os.sys.executable,
                    "-I",
                    "-B",
                    m.__file__,
                    "--compiler",
                    os.environ["SPX"],
                    "--operator",
                    "&&",
                    "--param",
                    "a:bool",
                    "--param",
                    "b:bool",
                    "--param",
                    "n:i64",
                ],
                input=json.dumps(xs).encode(),
                capture_output=True,
                timeout=20,
            )
            self.assertEqual(p.returncode, status, p.stderr)
            self.assertEqual(p.stdout, b"(a || b) && (n > 0)\n" if not status else b"")

    @unittest.skipUnless(os.environ.get("SPX"), "set SPX for live checks")
    def test_live_lazy_boundaries(self):
        compiler = Path(os.environ["SPX"])
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "predicate.spx"
            for op, neutral, stop in [("&&", "true", "false"), ("||", "false", "true")]:
                for stopped, trap in [(False, False), (True, True), (False, True)]:
                    leaves = [neutral] * 160
                    if stopped:
                        leaves[79] = stop
                    if trap:
                        leaves[80] = "1 / 0 == 0"
                    expr = m.checked(compiler, op, [], json.dumps(leaves).encode())
                    self.assertEqual(expr.count(op), 159)
                    path.write_text(m.module(expr, []))
                    p = subprocess.run(
                        [compiler, "interpret", path, "--function", "app.main"],
                        capture_output=True,
                        timeout=15,
                    )
                    outcome = json.loads(p.stdout)["payload"]["outcome"]
                    if trap and not stopped:
                        self.assertEqual(p.returncode, 1)
                        self.assertEqual(outcome["kind"], "failed")
                        self.assertEqual(outcome["status"]["class"], "arithmetic")
                    else:
                        self.assertEqual(p.returncode, 0)
                        value = stop if stopped else neutral
                        self.assertEqual(
                            outcome,
                            dict(
                                kind="returned",
                                type="i64",
                                value=str(int(value == "true")),
                            ),
                        )
