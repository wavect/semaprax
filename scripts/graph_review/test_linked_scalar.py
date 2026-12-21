"""Live scalar match projection and dependency regressions."""

import os
from pathlib import Path
import tempfile
import unittest

import linked_review as cli

ADAPTER = os.environ.get("SPX_LINKED_HIR")
SCRATCH = os.environ.get("SEMAPRAX_AUDIT_SCRATCH")
SOURCE = """module scalar.tests;
@id("scalar.literal") fn literal(x: i64) -> i64 { match x { 0 | 1 => 2, _ => 3, } }
@id("scalar.binding") fn binding(x: i64) -> i64 { match x { value => value, } }
@id("scalar.clean") fn clean(x: i64) -> i64 { match x { _ => 7, } }
@id("scalar.guard") fn guard(x: i64, y: bool) -> i64 { match x { 0 if y => 1, _ => 2, } }
@id("scalar.gate") fn gate(x: i64) -> i64 { 7 }
@id("scalar.after") fn after(x: i64, y: bool) -> i64 { match x { 0 | 1 if y => 1, _ => gate(2), } }
@id("scalar.main") fn main() -> i64 { 0 }
"""


@unittest.skipUnless(
    ADAPTER and SCRATCH, "supply SPX_LINKED_HIR and SEMAPRAX_AUDIT_SCRATCH"
)
class ScalarMatches(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.directory = tempfile.TemporaryDirectory(dir=SCRATCH)
        path = Path(cls.directory.name) / "scalar.spx"
        path.write_text(SOURCE)
        cls.subject = cli.checked(Path(ADAPTER), path, Path(SCRATCH), structured=True)

    @classmethod
    def tearDownClass(cls):
        cls.directory.cleanup()

    def check_flow(self, root, source, expected):
        policy = dict(
            schema="semaprax.linked-policy.v2",
            root="scalar." + root,
            sources=[dict(index=source)],
            sink=dict(kind="return"),
        )
        result = cli.evaluate(self.subject, cli.review.encode(policy))
        self.assertEqual(cli.counts(result), expected)

    def test_literal_or_and_binding(self):
        self.check_flow("literal", 0, [[0, "control", 1]])
        self.check_flow("binding", 0, [[0, "data", 1]])
        self.check_flow("clean", 0, [])

    def test_guard_fallthrough(self):
        self.check_flow("guard", 0, [[0, "control", 1]])
        self.check_flow("guard", 1, [[0, "control", 1]])
        policy = dict(
            schema="semaprax.linked-policy.v2",
            root="scalar.after",
            sources=[dict(index=0), dict(index=1)],
            sink=dict(
                kind="argument", function="scalar.gate", index=0, require_visit=True
            ),
        )
        report = cli.evaluate(self.subject, cli.review.encode(policy))
        self.assertEqual(cli.counts(report), [[0, "control", 1], [1, "control", 1]])
