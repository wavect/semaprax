import unittest

from postfix_trace import Refusal, binding, trace

SOURCE = b"5 4 -"
GENERATED = b"""module compiled;

@id("compiled.main")
fn main() -> i64
{
    let v0 = 5;
    let v1 = 4;
    let v2 = v0 - v1;
    v2
}
"""


class Trace(unittest.TestCase):
    def test_exact_rows_and_dependency_closure(self):
        complete = trace(SOURCE, GENERATED)
        self.assertEqual(complete["total"], 3)
        self.assertEqual(complete["selected"], None)
        self.assertEqual(
            complete["rows"], [[0, 0, "5", [], 5], [1, 2, "4", [], 4], [2, 4, "-", [0, 1], 1]]
        )
        self.assertEqual(trace(SOURCE, GENERATED, 0)["rows"], complete["rows"][:1])
        self.assertEqual(trace(SOURCE, GENERATED, 2)["rows"], complete["rows"])
        self.assertEqual(complete, trace(SOURCE, GENERATED, expect=complete["binding"]))

    def test_stale_and_bounds(self):
        digest = binding(SOURCE, GENERATED)
        for source, generated in [(SOURCE + b" ", GENERATED), (SOURCE, GENERATED + b" ")]:
            with self.assertRaises(Refusal) as raised:
                trace(source, generated, expect=digest)
            self.assertEqual(raised.exception.reason, "stale_binding")
        for at in [-1, 3, True]:
            with self.assertRaises(Refusal):
                trace(SOURCE, GENERATED, at)
        with self.assertRaises(Refusal):
            trace(b" " * 129, GENERATED)

    def test_bad_output_localizes(self):
        with self.assertRaises(Refusal) as raised:
            trace(SOURCE, GENERATED.replace(b"v0 - v1", b"v1 - v0"))
        self.assertEqual(raised.exception.reason, "invalid_pair")
        self.assertEqual(raised.exception.ordinal, 2)


if __name__ == "__main__":
    unittest.main()
