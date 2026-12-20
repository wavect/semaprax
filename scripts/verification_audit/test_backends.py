"""Only the explicit SPX, NODE, CLANG environment opts into local execution."""

import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import backends as b


class Controls(unittest.TestCase):
    def test_strict_outcomes(self):
        lanes = {
            key: dict(status="observed", outcome=b.scalar("-3")) for key in b.LANES
        }
        self.assertEqual(b.decision(lanes), "agreed_return")
        lanes["wasm"]["outcome"] = b.scalar("3")
        self.assertEqual(b.decision(lanes), "disagreement")
        lanes["wasm"] = {"status": "invalid_or_failed"}
        self.assertEqual(b.decision(lanes), "incomplete")
        del lanes["wasm"]
        self.assertEqual(b.decision(lanes), "incomplete")

    def test_refuse_malformed_observations(self):
        for value in ["-0", "01", True, str(2**63)]:
            with self.assertRaises(ValueError):
                b.scalar(value)
        with self.assertRaises(ValueError):
            b.interpreted({"kind": "failed", "status": {"code": 2}})
        with self.assertRaises(ValueError):
            b.native(70, b"3\n", b"SEMAPRAX contract failure\n  contract: requires x")
        with self.assertRaises(ValueError):
            b.wasm(0, b'{"status":"returned","status":"returned"}\n', b"")
        with self.assertRaises(ValueError):
            b.wasm(
                0,
                b'{"status":"contract_fail","message":"spx_contract_fail True","code":true,"memory_bytes":null,"depth_flag_exported":false}\n',
                b"",
            )

    def test_missing_or_changed_artifact(self):
        with tempfile.TemporaryDirectory() as name:
            work = Path(name)
            with patch.object(b.check, "run_command", return_value=(0, b"", b"")):
                with self.assertRaisesRegex(ValueError, "artifact"):
                    b.execute("wasm", Path("/compiler"), Path("/node"), work)

            def mutate(args, *unused, **kw):
                (work / "pkg").mkdir(exist_ok=True)
                (work / "pkg/app.wasm").write_bytes(str(args[0]).encode())
                return (0, b"", b"")

            with patch.object(b.check, "run_command", side_effect=mutate):
                with self.assertRaisesRegex(ValueError, "artifact drift"):
                    b.execute("wasm", Path("/compiler"), Path("/node"), work)


@unittest.skipUnless(
    all(os.environ.get(k) for k in ("SPX", "NODE", "CLANG")), "explicit tools required"
)
class Installed(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.path = self.work / "test.spx"
        self.compiler = Path(os.environ["SPX"])
        self.clang = Path(os.environ["CLANG"])
        self.node = Path(os.environ["NODE"])

    def run_case(self, value, node=None, clause="ensures result > 2"):
        self.path.write_text(f"""module probe;
@id("date.foo")
fn foo(x: i64) -> i64 requires x > 0 ensures result > 2 {{ x }}
@id("app.main")
fn main() -> i64 {clause} {{ foo({value}) }}
""")
        return b.audit(
            self.compiler, self.path, self.work, self.clang, node or self.node
        )

    def test_both_failures_and_return(self):
        for n, expected in [(0, b.contract(1)), (2, b.contract(2)), (3, b.scalar("3"))]:
            result = self.run_case(n)
            self.assertEqual(
                result["decision"],
                "agreed_return" if n == 3 else "agreed_failure",
                result,
            )
            for row in result["lanes"].values():
                self.assertEqual(row["outcome"], expected)
            self.assertEqual(list(self.work.iterdir()), [self.path])

    def test_missing_tool_and_unsupported(self):
        partial = self.run_case(3, self.work / "missing")
        self.assertEqual(partial["decision"], "incomplete")
        self.assertEqual(partial["lanes"]["wasm"]["status"], "unavailable")
        self.assertEqual(self.run_case(3, clause="")["decision"], "incomplete")

    def test_source_drift(self):
        execute = b.execute

        def drift(*args):
            self.path.write_bytes(b"// drift\n")
            return execute(*args)

        with patch.object(b, "execute", side_effect=drift):
            with self.assertRaisesRegex(ValueError, "drift"):
                self.run_case(3)
