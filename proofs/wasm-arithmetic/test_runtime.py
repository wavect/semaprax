"""Exact observations and hostile controls for checked scalar arithmetic."""

import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import runtime as rt  # noqa: E402


def wire(*rows):
    return b"".join(
        json.dumps(row, separators=(",", ":")).encode() + b"\n" for row in rows
    )


class RuntimeTests(unittest.TestCase):
    def test_emitted_runtime_is_pinned_and_bound_to_module(self):
        template = rt.RUNTIME.read_bytes()
        with self.assertRaisesRegex(ValueError, "template drift"):
            rt.scalar_runtime(template + b" ", b"module")
        with tempfile.TemporaryDirectory(dir=rt.HERE) as scratch:
            module = Path(scratch) / "app.wasm"
            module.write_bytes(b"module")
            runtime = module.with_name("semaprax.js")
            emitted = rt.scalar_runtime(template, module.read_bytes())
            self.assertIn(b"export const wasmSha256 =", emitted)
            self.assertIn(b"const SPX_WASM_SHA256 = wasmSha256;", emitted)
            self.assertNotIn(b"export const imports =", emitted)
            runtime.write_bytes(emitted)
            self.assertEqual(rt.emitted_runtime(module), emitted)
            for altered in (
                emitted + b" ",
                emitted[:-1],
                emitted.replace(b"checked(a + b,", b"checked(a - b,"),
                emitted.replace(b"const imports =", b"export const imports ="),
                rt.scalar_runtime(template, b"other module"),
            ):
                runtime.write_bytes(altered)
                with self.assertRaisesRegex(ValueError, "emitted scalar runtime drift"):
                    rt.emitted_runtime(module)

    def test_signed_quotients_and_remainders(self):
        for x, y, q, r in (
            (-7, 3, -2, -1),
            (7, -3, -2, 1),
            (-7, -3, 2, -1),
            (1, rt.MIN, 0, 1),
            (rt.MIN, 3, -3074457345618258602, -2),
            (rt.MAX, -1, -rt.MAX, 0),
        ):
            with self.subTest(x=x, y=y):
                self.assertEqual(rt.checked("div", x, y), q)
                self.assertEqual(rt.checked("mod", x, y), r)

    def test_scalar_status_inventory(self):
        for op, x, y, code in (
            ("add", rt.MAX, 1, 1),
            ("sub", rt.MIN, 1, 2),
            ("mul", rt.MIN, -1, 3),
            ("div", 0, 0, 4),
            ("div", rt.MIN, -1, 5),
            ("mod", rt.MIN, 0, 6),
            ("mod", rt.MIN, -1, 7),
            ("neg", rt.MIN, 0, 8),
        ):
            tree = (op, "x") if op == "neg" else (op, "x", "y")
            with self.subTest(op=op, code=code):
                row = rt.expected(tree, x, y)
                self.assertNotIn("value", row)
                self.assertEqual(
                    row["status"],
                    {
                        "schema": "semaprax.status.v1",
                        "domain_id": "semaprax.arithmetic.v1",
                        "code": code,
                    },
                )

    def test_first_fault_and_hostile_transcripts(self):
        tree = ("add", ("div", "x", "y"), ("neg", "x"))
        fault = rt.expected(tree, rt.MIN, 0)
        self.assertEqual(fault["events"], [["spx_div", str(rt.MIN), "0"]])
        self.assertEqual(fault["status"]["code"], 4)
        later = rt.expected(tree, rt.MIN, 1)
        self.assertEqual(later["status"]["code"], 8)
        self.assertEqual(later["events"][0], ["spx_div", str(rt.MIN), "1", str(rt.MIN)])
        success = rt.expected(tree, -7, 3)
        self.assertEqual(success["value"], "5")
        rows = [fault, success]
        raw = wire(*rows)
        stats = rt.validate(rows, raw)
        self.assertEqual(stats["recoveries"], 1)
        self.assertEqual(stats["failures"], {"4": 1})
        for altered in (
            wire(fault),
            wire(*rows, success),
            wire(success, fault),
            wire(dict(fault, value="0"), success),
            wire(
                dict(fault, events=fault["events"] + [["spx_neg", str(rt.MIN)]]),
                success,
            ),
            wire(fault, dict(success, events=list(reversed(success["events"])))),
            wire(fault, dict(success, value="4")),
            raw.replace(b"semaprax.arithmetic.v1", b"semaprax.runtime.v1"),
            raw.replace(b'"code":4', b'"code":8'),
            raw.replace(b'"code":4', b'"code":8,"code":4'),
            raw.replace(b'"code":4', b'"code":4.0'),
        ):
            with self.subTest(altered=altered), self.assertRaises(ValueError):
                rt.validate(rows, altered)

    def test_boundary_and_same_instance_recovery_schedule(self):
        rows = rt.probes(("mod", "x", "y"))
        self.assertTrue(any(row.get("status", {}).get("code") == 7 for row in rows))
        self.assertTrue(all("status" in row for row in rows[-258:-1]))
        self.assertIn("value", rows[-1])
        self.assertEqual(rows[-1]["events"][0][0], "spx_rem")
        no_success = rt.probes(("div", "x", ("sub", "y", "y")))
        self.assertEqual(rt.validate(no_success, wire(*no_success))["recoveries"], 0)


if __name__ == "__main__":
    unittest.main()
