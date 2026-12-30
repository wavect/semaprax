"""Opt-in recursive variant induction through checked word operations."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SOURCE = """module clock;
@id("clock.type")
variant Clock {
    @id("clock.tick") Tick { @id("clock.count") count: i64, },
    @id("clock.idle") Idle,
}
@id("clock.down")
fn down(clock: Clock) -> i64
    requires match clock { Clock::Tick { count: n } => n >= 0, Clock::Idle {} => true, }
    ensures result == i64_bit_and(0, 255)
{
    match clock {
        Clock::Tick { count: n } if n > 0 => i64_bit_and(down(Clock::Tick { count: n - 1 }), 255),
        Clock::Tick { count: n } => n,
        Clock::Idle {} => 0,
    }
}
@id("clock.main")
fn main() -> i64 ensures result == 0 { down(Clock::Tick { count: 8 }) }
"""


@unittest.skipUnless(
    os.environ.get("SPX")
    and Path(os.environ["SPX"]).is_absolute()
    and importlib.util.find_spec("z3"),
    "absolute SPX and Z3 required",
)
class LiveVariantWordEdges(unittest.TestCase):
    def test_variant_induction_word_operand_tracks_recursive_edge(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            source = root / "input.spx"

            def run(text):
                source.write_text(text)
                return subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / "verify_contracts.py",
                        "--compiler",
                        os.environ["SPX"],
                        "--scratch",
                        root,
                        "--source",
                        source,
                        "--variant-induction",
                    ],
                    capture_output=True,
                    timeout=120,
                )

            proved = run(SOURCE)
            self.assertEqual(
                proved.returncode, 0, (proved.stderr, proved.stdout[-900:])
            )
            report = json.loads(proved.stdout)
            self.assertEqual(report["engine"], "variant_induction")
            self.assertEqual(report["status"], "proved")
            row = next(
                item for item in report["functions"] if item["id"] == "clock.down"
            )
            self.assertTrue(
                any(item["reason"] == "strict descent" for item in row["obligations"])
            )

            helper = '\n@id("clock.helper")\nfn helper(n: i64) -> i64 ensures result == n { n }\n'
            hostile = (
                SOURCE.replace("i64_bit_and(0, 255)", "i64_bit_and(helper(0), 255)")
                + helper
            )
            refused = run(hostile)
            self.assertEqual(
                refused.returncode, 2, (refused.stderr, refused.stdout[-900:])
            )
            self.assertEqual(refused.stdout, b"")
            self.assertIn(b"calls in contracts", refused.stderr)
