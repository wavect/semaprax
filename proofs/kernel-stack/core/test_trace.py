"""Private global exposure, reset, exception and lossless trace controls."""

import json
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from core import trace  # noqa: E402

# Raw compiler output for fn main() -> i64 { main() }. The only exit is
# depth refusal. The wrapper and recursive calls both target function 7.
RECURSIVE = bytes.fromhex("""
0061736d0100000001140460027e7e017e60017e017e60017f006000017e026d
0703656e76077370785f616464000003656e76077370785f737562000003656e
76077370785f6d756c000003656e76077370785f646976000003656e76077370
785f72656d000003656e76077370785f6e6567000103656e76117370785f636f
6e74726163745f6661696c000203030203030606017f0141000b0711010d7365
6d61707261785f6d61696e00080a31022601017e230041016a24002300418002
4b044041121006000b10072100230041016b240020000b08004100240010070b
""")


def status(domain, code):
    return {
        "status": {
            "schema": "semaprax.status.v1",
            "domain_id": f"semaprax.{domain}.v1",
            "code": code,
        }
    }


def wire(outcome, depth, events):
    return json.dumps(
        dict(outcome=outcome, depth=depth, events=events), separators=(",", ":")
    ).encode()


class TraceTests(unittest.TestCase):
    def test_only_the_export_section_changes(self):
        old = b"\x07\x11\x01\x0dsemaprax_main\x00\x08"
        new = b"\x07\x19\x02\x0dsemaprax_main\x00\x08\x05depth\x03\x00"
        exposed = trace.expose(RECURSIVE)
        self.assertEqual(exposed, RECURSIVE.replace(old, new))
        for bad in (exposed, RECURSIVE[:-1], RECURSIVE.replace(b"spx_add", b"spx_sub")):
            with self.assertRaises(ValueError):
                trace.expose(bad)

    def test_recursive_refusal_survives_reuse_and_hostile_globals(self):
        node = shutil.which("node")
        self.assertIsNotNone(node, "Node is required for the depth probe")
        with tempfile.TemporaryDirectory(dir=trace.HERE) as scratch:
            directory = Path(scratch)
            module, runtime = directory / "app.wasm", directory / "semaprax.js"
            emitted = trace.artifacts.expected_runtime(
                trace.artifacts.RUNTIME.read_bytes(), RECURSIVE
            )
            module.write_bytes(RECURSIVE)
            runtime.write_bytes(emitted)
            self.assertEqual(
                trace.observe(Path(node), directory, module),
                dict(outcome=status("runtime", 1), depth=257, events=[[6, [18], None]]),
            )
            self.assertEqual(module.read_bytes(), RECURSIVE)
            self.assertEqual(runtime.read_bytes(), emitted)
            self.assertEqual(set(directory.iterdir()), {module, runtime})
            runtime.write_bytes(emitted + b" ")
            with self.assertRaisesRegex(ValueError, "runtime drift"):
                trace.observe(Path(node), directory, module)

    def test_lossless_i64_and_terminal_fault(self):
        low, high = -(1 << 63), (1 << 63) - 1
        events = [[0, [str(low), str(high)], "-1"], [3, [str(low), "-1"], None]]
        observed = trace.validate(wire(status("arithmetic", 5), 2, events))
        self.assertEqual(
            observed["events"], [[0, [low, high], -1], [3, [low, -1], None]]
        )
        self.assertEqual(
            trace.validate(wire({"value": "-1"}, 0, events[:1]))["events"],
            [[0, [low, high], -1]],
        )

    def test_contract_refusal(self):
        product = [2, ["6", "7"], "42"]
        for code in (1, 2):
            refusal = [6, [str(code)], None]
            raw = wire(status("contract", code), 3, [product, refusal])
            self.assertEqual(trace.validate(raw)["events"][-1], [6, [code], None])
            for depth, last in (
                (0, refusal),
                (257, refusal),
                (3, [6, [str(3 - code)], None]),
                (3, [6, ["18"], None]),
                (3, product),
            ):
                raw = wire(status("contract", code), depth, [product, last])
                with self.subTest(raw=raw), self.assertRaises(ValueError):
                    trace.validate(raw)

    def test_rejects_malformed_or_inconsistent_traces(self):
        value, guard, fault = (
            {"value": "7"},
            status("runtime", 1),
            status("arithmetic", 4),
        )
        refusal, division = [6, ["18"], None], [3, ["7", "0"], None]
        for outcome, depth, events in (
            (value, False, []),
            (value, 1, []),
            (value, 0, [division]),
            (value, 0, [[True, ["1", "2"], "3"]]),
            (value, 0, [[0, ["1", "2"], 3]]),
            (value, 0, [[0, ["1", "2"], "9223372036854775808"]]),
            (value, 0, [[5, ["-0"], "0"]]),
            (value, 0, [[5, ["1", "2"], "-1"]]),
            (guard, 256, [refusal]),
            (guard, 257, [[6, ["17"], None]]),
            (guard, 257, [[6, ["18"], "0"]]),
            (guard, 257, [division]),
            (fault, 0, [division]),
            (fault, 1, []),
            (fault, 1, [division, division]),
            (fault, 1, [[4, ["7", "0"], None]]),
        ):
            with (
                self.subTest(depth=depth, events=events),
                self.assertRaises(ValueError),
            ):
                trace.validate(wire(outcome, depth, events))


if __name__ == "__main__":
    unittest.main()
