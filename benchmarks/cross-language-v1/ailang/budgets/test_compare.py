import copy
import unittest

import compare


def static_report():
    return {
        "authority": "none",
        "runtime_enforcement": False,
        "bound": {
            "status": "known",
            "effects": {compare.EFFECT: 1},
            "normal_return_lower": {compare.EFFECT: 1},
        },
        "policy": [{"effect": compare.EFFECT, "status": "within_static_limit"}],
        "minimum_policy": [
            {"effect": compare.EFFECT, "status": "meets_static_minimum"}
        ],
    }


class BudgetControls(unittest.TestCase):
    def test_exact_published_template_and_output_controls(self):
        self.assertEqual(
            compare.ailang_source("atmin"),
            b"""module atmin
import std/io (println)
export func main() -> () ! {IO @min=1} {
  println("A");
  ()
}
""",
        )
        expected = b"Error: execution failed: effect 'IO' budget underrun: min=1, actual=0\nHint: Ensure the function actually performs at least 1 IO operation(s)\n"
        compare.validate_ailang("atmin", 1, b"A\n", expected)
        for status, stdout, stderr in (
            (0, b"A\n", expected),
            (1, b"", expected),
            (1, b"A\n", expected.replace(b"actual=0", b"actual=1")),
        ):
            with self.assertRaises(ValueError):
                compare.validate_ailang("atmin", status, stdout, stderr)
        with self.assertRaises(ValueError):
            compare.ailang_source("unknown")

    def test_single_and_double_write_fixtures_are_distinct(self):
        one, two = compare.spx_source(1), compare.spx_source(2)
        self.assertEqual(one.count(b"stdout_write(view)"), 1)
        self.assertEqual(two.count(b"stdout_write(view)"), 2)
        self.assertIn(b"[65u8, 10u8]", one)
        self.assertIn(b"write0 == 2usize", one)
        with self.assertRaises(ValueError):
            compare.spx_source(True)

    def test_policy_controls_do_not_silently_accept_malformed(self):
        report = static_report()
        compare.validate_policy(
            report, 0, 1, 1, "within_static_limit", "meets_static_minimum", 0
        )
        for field in ("runtime", "bound", "effect", "minimum", "status"):
            bad = copy.deepcopy(report)
            if field == "runtime":
                bad["runtime_enforcement"] = True
            if field == "bound":
                bad["bound"]["effects"][compare.EFFECT] = 0
            if field == "effect":
                bad["policy"][0]["effect"] = "wrong"
            if field == "minimum":
                bad["minimum_policy"][0]["status"] = "unknown"
            status = 3 if field == "status" else 0
            with self.subTest(field=field), self.assertRaises(ValueError):
                compare.validate_policy(
                    bad, status, 1, 1, "within_static_limit", "meets_static_minimum", 0
                )


if __name__ == "__main__":
    unittest.main()
