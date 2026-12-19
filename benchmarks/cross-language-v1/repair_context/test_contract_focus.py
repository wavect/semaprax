"""Live projections. Set SPX to a local compiler before running this file."""

import json
import os
from pathlib import Path
import tempfile
import unittest

from common import (
    CheckedFailure,
    compiler_argv,
    compiler_identity,
    sha256,
    TokenCounter,
    PINNED_TOKENIZERS,
)
from contract_focus import focus, review, select

SOURCE = b"""module contracts;
@id("review.free")
fn free(x: i64) -> i64 { x }
@id("review.independent")
fn loose(result_copy: i64) -> i64
    requires result_copy >= 0
    ensures result_copy >= 0
{ result_copy }
@id("review.weak")
fn weak(x: i64) -> i64
    ensures result == result
{ x }
@id("review.linked")
fn linked(x: i64) -> i64
    requires x <= 10
    ensures x <= 10
    ensures result == x + 1
{ x + 1 }
@id("review.main")
fn main() -> i64 { linked(9) }
"""


@unittest.skipUnless(os.getenv("SPX"), "explicit local compiler required")
class ContractReview(unittest.TestCase):
    def test_selection(self):
        compiler = compiler_argv(Path(os.environ["SPX"]))
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "input.spx"
            path.write_bytes(SOURCE)
            digest = sha256(SOURCE)
            output, d, g = review(compiler, path, digest, "review.linked", 4096)
            doc, graph = json.loads(d), json.loads(g)

            def get(name, limit=4096):
                return json.loads(focus(doc, graph, "review." + name, digest, limit))

            self.assertEqual(get("free")["result_use"], "no_postcondition")
            self.assertEqual(get("independent")["result_indices"], [])
            self.assertEqual(get("independent")["result_use"], "result_independent")
            self.assertEqual(
                get("weak")["warnings"], [{"index": 0, "warning": "reflexive_result_comparison"}]
            )
            linked = get("linked", len(output))
            self.assertEqual(linked["result_indices"], [1])
            self.assertEqual(linked["inputs"], [["x", "i64"]])
            self.assertEqual(linked["requires"], ["x <= 10"])
            self.assertEqual(linked["effects"], [])
            self.assertNotIn(b"review.free", output)
            self.assertNotIn(b"body", output)
            with self.assertRaisesRegex(CheckedFailure, "budget_exceeded"):
                get("linked", len(output) - 1)
            with self.assertRaisesRegex(CheckedFailure, "missing_or_ambiguous"):
                get("missing")
            with self.assertRaisesRegex(CheckedFailure, "missing_or_ambiguous"):
                select(doc["declarations"] * 2, "review.free")
            path.write_bytes(SOURCE + b"\n")
            with self.assertRaisesRegex(CheckedFailure, "stale_source"):
                review(compiler, path, digest, "review.free", 4096)
            if os.environ.get("COUNT_FOCUS"):
                counter = TokenCounter()
                print(
                    json.dumps(
                        {
                            "compiler": compiler_identity(compiler, path.parent, 15),
                            "source": digest,
                            "counts": {
                                name: {
                                    k: counter.count(data, name)
                                    for k, data in dict(
                                        focus=output, doc=d, graph=g, source=SOURCE
                                    ).items()
                                }
                                for name in PINNED_TOKENIZERS
                            },
                        },
                        indent=2,
                    )
                )


if __name__ == "__main__":
    unittest.main()
