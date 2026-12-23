import unittest
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from refusals import PROBES, STATUS, probe_source, verify_refusal


class Refusals(unittest.TestCase):
    def test_exact_status_and_reject_unrelated_failures(self):
        located = (
            b"  contract: requires right != 0 in v005.safe_div\n"
            b"  arguments: left = 1, right = 0\n  source: probe.spx:5:14\n"
        )
        self.assertTrue(verify_refusal(1, b"", STATUS))
        self.assertTrue(verify_refusal(1, b"", STATUS + located))
        for status, stdout, stderr in [
            (2, b"", STATUS),
            (0, b"", STATUS),
            (True, b"", STATUS),
            (1, b"output\n", STATUS),
            (1, b"", b"parse error\n"),
            (1, b"", STATUS + b"extra\n"),
            (1, b"", STATUS + located + b"extra\n"),
            (1, b"", STATUS + located.replace(b"requires", b"ensures")),
            (1, b"", located),
            (1, b"", STATUS[:-1]),
        ]:
            with (
                self.subTest(status=status, stdout=stdout, stderr=stderr),
                self.assertRaises(ValueError),
            ):
                verify_refusal(status, stdout, stderr)

    def test_fixed_probes_and_minimum_literal(self):
        self.assertEqual(len(PROBES), len(set((p[0], p[1]) for p in PROBES)))
        self.assertEqual(
            {name for name, _, _ in PROBES},
            {"v001", "v002", "v004", "v005", "v006", "v007", "v008", "v009", "v010"},
        )
        fixture = b'module sample;\n\n@id("app.main")\nfn main() -> i64\n{\n    abs_val(7)\n}\n'
        changed = probe_source(fixture, "abs_val(-9223372036854775807 - 1)")
        self.assertIn(b"    abs_val(-9223372036854775807 - 1)\n", changed)
        self.assertEqual(
            fixture.split(b'@id("app.main")')[0], changed.split(b'@id("app.main")')[0]
        )


if __name__ == "__main__":
    unittest.main()
