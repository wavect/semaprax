"""Offline corruption controls for the historical #946 transcript reader."""
import re
import unittest

from scope import HERE, check_invocations, parse_controls


class TranscriptTests(unittest.TestCase):
    def setUp(self):
        self.text = {suffix: (HERE / f"scope-baseline{suffix}.txt").read_text()
                     for suffix in ("", "-alternating", "-lookup", "-status")}

    def parse(self, suffix=None, changed=None):
        return parse_controls(lambda key, *_: changed if key == suffix else self.text[key])

    def test_every_observation_must_be_valid_and_released(self):
        for suffix, text in self.text.items():
            for record in re.finditer(r"Metrics \{[^{}]+\}", text):
                for before, after in (("invalid: false", "invalid: true"), ("live: 0", "live: 1")):
                    with self.subTest(suffix=suffix, offset=record.start(), field=before):
                        bad = record[0].replace(before, after)
                        with self.assertRaises(ValueError):
                            self.parse(suffix, text[:record.start()] + bad + text[record.end():])

    def test_required_rows_cannot_disappear_or_repeat(self):
        for suffix, text in self.text.items():
            for index, row in enumerate(text.splitlines(keepends=True)):
                with self.subTest(suffix=suffix, index=index):
                    for replacement in ("", row + row):
                        with self.assertRaises(ValueError):
                            self.parse(suffix, text.replace(row, replacement, 1))

    def test_first_refusals_fit_the_exact_invoice(self):
        for layout in ("baseline", "candidate"):
            for suffix in ("", "-alternating", "-status"):
                text = (HERE / f"scope-{layout}{suffix}.txt").read_text(encoding="utf-8")
                exact = check_invocations(text)
                refusals = list(re.finditer(
                    r"^invocation limit=\d+ floor=\d+ ok=false failed=true used=\d+ "
                    r"first=Some\(\((\d+),", text, re.MULTILINE))
                self.assertEqual(len(refusals), 3)
                # Even matching short and reserved amounts can both be wrong.
                together = text
                for match in reversed(refusals[:2]):
                    together = (together[:match.start(1)] + str(int(match[1]) + 1)
                                + together[match.end(1):])
                with self.assertRaises(ValueError):
                    check_invocations(together)
                for case, match in zip(("short", "reserved", "zero"), refusals):
                    # An oversized request can still exceed available funds
                    # and leave all other fields internally consistent.
                    changes = (0, exact + 1) if case == "zero" else (int(match[1]) + 1,)
                    for amount in changes:
                        with self.subTest(layout=layout, suffix=suffix, case=case, amount=amount):
                            changed = text[:match.start(1)] + str(amount) + text[match.end(1):]
                            with self.assertRaises(ValueError):
                                check_invocations(changed)

    def test_bad_accounting_and_forged_scopes(self):
        for pattern, replacement in (
            (r"freed: [1-9]\d*", "freed: 0"),
            (r"highwater: [1-9]\d*", "highwater: 0"),
            (r"reallocations: \d+", "reallocations: 999999999"),
            (r"live: 0", "live: 0, live: 0"),
            (r"invalid: false", "unknown: false"),
            (r"scope nested overflow=true", "scope nested overflow=false"),
            (r"duplicate tiny SPX-H006", "duplicate tiny SPX-H000"),
            (r"(session leaf exact ok work=\d+ local=)\d+", r"\g<1>1"),
            (r"(session leaf floor ok work=)\d+", r"\g<1>1"),
            (r"(session leaf reserved paid work=0 local=0 debit=)\d+", r"\g<1>1"),
            (r"(session leaf short paid work=)0", r"\g<1>1"),
            (r"(producer leaf ordinary exact=)\d+", r"\g<1>0"),
        ):
            with self.subTest(pattern=pattern):
                changed, count = re.subn(pattern, replacement, self.text[""], count=1)
                self.assertEqual(count, 1)
                with self.assertRaises(ValueError):
                    self.parse("", changed)

    def test_field_order_and_valid_layout_costs_are_independent(self):
        original = self.parse()
        changed = self.text[""]
        changed = re.sub(r"allocated: (\d+), freed: \1",
                         lambda m: f"freed: {int(m[1])+1}, allocated: {int(m[1])+1}"
                         if int(m[1]) else m[0], changed)
        self.assertNotEqual(changed, self.text[""])
        self.assertEqual(original, self.parse("", changed))


if __name__ == "__main__":
    unittest.main()
