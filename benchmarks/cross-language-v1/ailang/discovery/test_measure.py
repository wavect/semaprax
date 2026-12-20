"""Offline controls for the fixed live discovery observation."""

import unittest
import measure


class Discovery(unittest.TestCase):
    def test_exact_bounded_source_extraction(self):
        sep = ("─" * 60).encode()
        body = b"module examples/runnable/contracts/demo\nexport func fibonacci(x: int) -> int { x }\n"
        wire = b"header\n" + sep + b"\n" + body + b"\n" + sep + b"\n"
        self.assertIn(body, measure.extract_show(wire))
        for bad in (
            b"error",
            sep + b"\nmodule x\n" + sep,
            sep + b"\nmodule examples/runnable/contracts/x\n" + sep,
        ):
            with self.assertRaises(ValueError):
                measure.extract_show(bad)

    def test_cost_counts_exact_utf8(self):
        class Counter:
            def count(self, data, name):
                return len(data)

        data = "é\n".encode()
        measured = measure.cost(Counter(), data)
        self.assertEqual(measured["bytes"], 3)
        self.assertEqual(measured["sha256"], measure.search.digest(data))
