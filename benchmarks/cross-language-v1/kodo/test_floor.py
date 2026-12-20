"""Show why a sign check alone misses a wrong integer square root."""

import math
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from verify import HERE, source_for


class Floor(unittest.TestCase):
    def test_ten_steps_may_stop_above_floor(self):
        # Arithmetic model of the positive-input iteration in pinned v010.
        for n, observed in [(24, 5), (1000000, 1033)]:
            x = n // 2
            for _ in range(10):
                x = (x + n // x) // 2
            self.assertEqual(x, observed)
            self.assertGreater(x, math.isqrt(n))

    @unittest.skipUnless(os.getenv("SPX"), "set SPX to a compiled semaprax binary")
    def test_nonnegative_wrong_results_refused(self):
        source = source_for((HERE / "v010.spx").read_bytes(), "isqrt(24)")
        start = source.index(b"\n{\n") + 3
        end = source.index(b"\n}", start)
        with tempfile.TemporaryDirectory() as work:
            for wrong in (0, 3, 5, 9223372036854775807):
                path = Path(work) / "wrong.spx"
                path.write_bytes(
                    source[:start] + f"    {wrong}".encode() + source[end:]
                )
                result = subprocess.run(
                    [os.environ["SPX"], "run", path], capture_output=True, timeout=30
                )
                self.assertEqual(result.returncode, 1)
                self.assertEqual(result.stdout, b"")
                self.assertEqual(
                    result.stderr,
                    b"single-file execution failed with language status semaprax.status.v1/semaprax.contract.v1/2 (an `ensures` postcondition was false)\n",
                )
