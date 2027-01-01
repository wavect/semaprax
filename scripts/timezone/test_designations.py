"""Designation (abbreviation) changes read from synthetic TZif data."""

from datetime import datetime, timezone
import io
import unittest
from zoneinfo import ZoneInfo

from test_timezone import END, EST, START, SYNTHETIC, tzif, utc
from tzif import DAY, MAX_TRANSITIONS, ZoneError, parse


class Designations(unittest.TestCase):
    def test_names_match_zoneinfo(self):
        for zone, data in SYNTHETIC.items():
            with self.subTest(zone=zone):
                oracle = ZoneInfo.from_file(io.BytesIO(data), key=zone)
                initial, changes = parse(data).designations(START, END)
                instants = set(range(START, END, DAY // 2))
                for instant, _ in changes:
                    instants |= {instant - 1, instant, instant + 1}
                for instant in sorted(instants):
                    name = initial
                    for change, value in changes:
                        if change <= instant:
                            name = value
                    moment = datetime.fromtimestamp(instant, timezone.utc)
                    expected = moment.astimezone(oracle).tzname()
                    self.assertEqual(name, expected, instant)

    def test_explicit_change_that_preserves_the_offset(self):
        change = utc(2020, 1, 1)
        types = [(10800, 0, "MSK"), (10800, 0, "+03")]
        zone = parse(tzif([(change, 1)], types, "<+03>-3"))
        self.assertEqual(zone.window(START, END).changes, ())
        self.assertEqual(zone.designations(START, END), ("MSK", ((change, "+03"),)))
        # The start is inclusive and the end is exclusive.
        self.assertEqual(zone.designations(change, END), ("+03", ()))
        self.assertEqual(zone.designations(START, change), ("MSK", ()))

    def test_footer_with_equal_offsets(self):
        zone = parse(tzif([], [(0, 0, "AAA")], "AAA0BBB0,M3.2.0,M11.1.0"))
        start, end = utc(2020, 1, 1), utc(2021, 1, 1)
        self.assertEqual(zone.window(start, end).changes, ())
        expected = ((utc(2020, 3, 8, 2), "BBB"), (utc(2020, 11, 1, 2), "AAA"))
        self.assertEqual(zone.designations(start, end), ("AAA", expected))

    def test_footer_time_that_leads_into_the_previous_year(self):
        footer = "AAA0BBB,J1/-1,J100/0"
        zone = parse(tzif([], [(0, 0, "AAA")], footer, version=b"3"))
        begin, finish = utc(2020, 12, 31, 23), utc(2021, 4, 9, 23)
        self.assertEqual(
            zone.designations(utc(2020, 12, 1), utc(2021, 6, 1)),
            ("AAA", ((begin, "BBB"), (finish, "AAA"))),
        )
        self.assertEqual(zone.designations(begin, finish), ("BBB", ()))

    def test_zones_without_changes(self):
        fixed = parse(tzif([], [(0, 0, "UTC")], "UTC0"))
        self.assertEqual(fixed.designations(START, END), ("UTC", ()))
        permanent = parse(tzif([], EST, "XXX3EDT4,0/0,J365/23"))
        self.assertEqual(permanent.designations(START, END), ("EDT", ()))

    def test_unsafe_names_are_refused_only_for_text(self):
        for name in ("", "A B", 'A"B', "A" * 17):
            with self.subTest(name=name):
                types = [(0, 0, name), (0, 0, "UTC")]
                zone = parse(tzif([(utc(2020, 1, 1), 1)], types, "UTC0"))
                zone.window(START, END)
                with self.assertRaisesRegex(ZoneError, "unsafe"):
                    zone.designations(START, END)
        zone = parse(tzif([], [(0, 0, "UTC")], "A" * 17 + "0"))
        with self.assertRaisesRegex(ZoneError, "unsafe"):
            zone.designations(START, END)

    def test_handoff_names_must_agree(self):
        change = utc(2020, 1, 1)
        zone = parse(tzif([(change, 0)], EST, "CDT5"))
        for start in (START, change, change + DAY):
            with self.subTest(start=start):
                zone.window(start, END)
                with self.assertRaisesRegex(ZoneError, "footer designation"):
                    zone.designations(start, END)
        # The footer does not govern a range that ends at the last transition.
        self.assertEqual(zone.designations(START, change), ("EST", ()))

    def test_missing_coverage_is_refused(self):
        change = utc(2020, 1, 1)
        for data in (
            tzif([(change, 0)], EST, ""),
            tzif([(change, 1)], [(0, 0, "-00"), *EST], "EST5"),
            tzif([], [(0, 0, "-00")], "<-00>0"),
        ):
            with self.assertRaisesRegex(ZoneError, "insufficient rule coverage"):
                parse(data).designations(START, END)

    def test_change_limit(self):
        types = [(-18000, 0, "EST"), (-18000, 0, "XST")]

        def zone(count):
            changes = [(START + 1 + i, (i + 1) % 2) for i in range(count)]
            return parse(tzif(changes, types, f"{types[count % 2][2]}5"))

        _, changes = zone(MAX_TRANSITIONS).designations(START, END)
        self.assertEqual(len(changes), MAX_TRANSITIONS)
        excessive = zone(MAX_TRANSITIONS + 1)
        self.assertEqual(excessive.window(START, END).changes, ())
        with self.assertRaisesRegex(ZoneError, "designation changes"):
            excessive.designations(START, END)


if __name__ == "__main__":
    unittest.main()
