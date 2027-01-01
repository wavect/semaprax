"""Opt-in live CLI discovery without importing site packages or Z3."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
EXAMPLES = (HERE / "../../examples/request-web").resolve()
COMPILER = os.environ.get("SPX_ACTION_COMPILER")


@unittest.skipUnless(
    COMPILER and Path(COMPILER).is_absolute(), "absolute SPX_ACTION_COMPILER required"
)
class LiveListActions(unittest.TestCase):
    def test_action_inventory_and_refusals(self):
        tracker = (EXAMPLES / "tracker.spx").read_text()
        stock = (EXAMPLES / "stock.spx").read_text()
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            source = root / "input.spx"

            def run(text, code, *extra):
                source.write_text(text)
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-S",
                        "-B",
                        str(HERE / "verify_actions.py"),
                        "--list-actions",
                        "--source",
                        str(source),
                        "--compiler",
                        COMPILER,
                        "--scratch",
                        str(root),
                        *map(str, extra),
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(proc.returncode, code, (proc.stderr, proc.stdout))
                if code == 2:
                    self.assertEqual(proc.stdout, b"")
                    return []
                return proc.stdout.decode().splitlines()

            lines = run(tracker, 0)
            self.assertEqual(len(lines), 3)
            for name in ("start", "cancel", "finish"):
                line = next(line for line in lines if f"request_action_{name}" in line)
                for part in (f"requests.{name}", "state", "input_ticket"):
                    self.assertIn(part, line)
            lines = run(stock, 0)
            self.assertEqual(len(lines), 1)
            for part in (
                "stock.reserve",
                "stock_action_reserve",
                "available",
                "reserved",
                "input_units",
                "empty",
            ):
                self.assertIn(part, lines[0])
            no_id = tracker.replace('@id("requests.finish")\n', "")
            lines = run(no_id, 0)
            self.assertEqual(len(lines), 3)
            line = next(line for line in lines if "request_action_finish" in line)
            self.assertIn("add @id", line)
            for options in (
                ("--verify", root / "receipt.json"),
                ("--explain",),
                ("--verdict",),
                ("--max-bytes", "8"),
            ):
                with self.subTest(options=options):
                    run(tracker, 2, *options)
            run("module empty; record Empty { value: i64, }", 2)


if __name__ == "__main__":
    unittest.main()
