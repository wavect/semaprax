"""Offline checks of the committed receipt. No tokenizer or compiler is loaded."""

import json
from pathlib import Path
import unittest

import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import forms  # noqa: E402

LOCAL = json.loads((HERE / "local.json").read_bytes())


class Receipt(unittest.TestCase):
    def test_rows_match_the_programs_and_the_recorded_competitors(self):
        items = list(forms.programs())
        self.assertEqual(len(items), len(LOCAL["rows"]))
        seen = set()
        for item, row in zip(items, LOCAL["rows"], strict=True):
            suite, task, file, lines, want, recorded, _ = item
            self.assertEqual((suite, task, want), (row["suite"], row["task"], row["expected"]))
            if suite != "ailang":
                self.assertEqual(recorded, row["recorded"])
            base = (HERE / "short" / (file + ".spx")).read_text()
            short = base if lines is None else forms.with_main(base, lines)
            if file not in seen:
                self.assertEqual(short, base)
            seen.add(file)
            for form, text in {
                "short": short,
                "short_tight": forms.tight(short),
                "short_auto_ids": forms.ID_LINE.sub("", short),
            }.items():
                self.assertEqual(row[form]["sha256"], forms.sha256(text.encode()))
                self.assertEqual(row[form]["bytes"], len(text.encode()))

    def test_totals_add_up(self):
        for suite, totals in LOCAL["totals"].items():
            rows = [row for row in LOCAL["rows"] if row["suite"] == suite]
            self.assertEqual(totals["programs"], len(rows))
            for form in forms.FORMS:
                self.assertEqual(totals[form], forms.add(rows, form))
        functions = LOCAL["functions"]
        self.assertEqual(len(functions["rows"]), 20)
        for key, total in functions["totals"].items():
            self.assertEqual(total, forms.add(functions["rows"], key))

    def test_each_construct_changes_the_recorded_number_of_programs(self):
        self.assertEqual(set(LOCAL["constructs"]), set(forms.CONSTRUCTS))
        sources = [p.read_text() for p in (HERE / "short").iterdir()]
        for label, change in forms.CONSTRUCTS.items():
            count = sum(change(source) != source for source in sources)
            self.assertEqual(LOCAL["constructs"][label]["programs"], count, label)

    def test_a_removed_construct_leaves_the_rest_of_the_program(self):
        source = (HERE / "short/kodo_v019.spx").read_text()
        for label, change in forms.CONSTRUCTS.items():
            self.assertIn("if a > b { out[j] = b;", change(source), label)
        gcd = (HERE / "short/thera_gcd.spx").read_text()
        self.assertEqual(forms.CONSTRUCTS["mutable_copy_of_parameter"](gcd), gcd)


if __name__ == "__main__":
    unittest.main()
