import os
from pathlib import Path
import subprocess
import sys
import unittest

import find_library as find
from measure_library import CASES, measure
from audit import CATALOG, parse


class Lookup(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.raw = CATALOG.read_bytes()
        cls.catalog = find.inventory(cls.raw)

    def answer(self, query, **options):
        return parse(find.page(self.catalog, query, **options))

    def test_recipes(self):
        for query, options, _, expected in CASES:
            with self.subTest(query=query):
                p = self.answer(query, **options)
                self.assertEqual(p["matches"], len(expected))
                self.assertIsNone(p["next"])
                self.assertEqual([r["id"] for r in p["rows"]], expected)

    def test_exact_identity_across_catalog(self):
        for name, row in self.catalog[1].items():
            page = self.answer(name)
            self.assertEqual(page["mode"], "id")
            self.assertEqual(page["rows"], [row])
        csv = self.answer("std.data.csv.record-field-into")["rows"][0]
        self.assertEqual(csv["module"], "std.data.csv.decode")
        self.assertEqual(csv["dependency"], 'std.data.csv = "^0.1.0"')

    def test_no_implicit_id_repair(self):
        for query in (
            "std.text.has",
            "std.Text.contains",
            "std.text.contains.",
            "vector contains",
            "map membership",
        ):
            self.assertEqual(self.answer(query)["matches"], 0)

    def test_filter_intersection(self):
        (row,) = self.answer("index_of", effect="process.environment.read")["rows"]
        self.assertEqual(row["id"], "std.env.index-of")
        self.assertEqual(row["effects"], ["process.environment.read"])
        self.assertEqual(
            self.answer("index_of", profile=row["required_profile"], effect="none")[
                "matches"
            ],
            0,
        )
        self.assertEqual(
            self.answer("std.int.decimal.add", target="native-c11")["matches"], 1
        )
        self.assertEqual(
            self.answer("std.int.decimal", target="core-wasm")["matches"], 0
        )

    def test_bad_selectors(self):
        for key in ("profile", "target", "effect"):
            with self.assertRaisesRegex(ValueError, "unknown"):
                self.answer("text", **{key: "absent"})
        for query in ("", " ", "._-", " std.text.has", "get ", "é", "a\tb", "x" * 129):
            with self.assertRaisesRegex(ValueError, "invalid query"):
                self.answer(query)

    def test_walk_all_pages(self):
        seen = []
        cursor = None
        for _ in range(len(self.catalog[1])):
            raw = find.page(self.catalog, "std", cursor=cursor)
            self.assertLessEqual(len(raw), 2048)
            p = parse(raw)
            self.assertEqual(p["matches"], len(self.catalog[1]))
            self.assertEqual(p["offset"], len(seen))
            seen.extend(r["id"] for r in p["rows"])
            cursor = p["next"]
            if cursor is None:
                break
        self.assertIsNone(cursor)
        self.assertEqual(seen, sorted(self.catalog[1]))

    def test_byte_boundary_and_invalid_limits(self):
        query = "std.fs.read"
        raw = find.page(self.catalog, query)
        self.assertTrue(raw.endswith(b"\n"))
        self.assertEqual(raw, find.page(self.catalog, query, max_bytes=len(raw)))
        for limit in (255, 16385, len(raw) - 1, -1, True):
            with self.assertRaises(ValueError):
                self.answer(query, max_bytes=limit)

    def test_cursor_invalidations(self):
        cursor = self.answer("json")["next"]
        self.assertIsNotNone(cursor)
        for option in (
            dict(target="native-c11"),
            dict(effect="none"),
            dict(profile="useful-data.v1"),
        ):
            with self.assertRaisesRegex(ValueError, "stale"):
                self.answer("json", cursor=cursor, **option)
        with self.assertRaisesRegex(ValueError, "stale"):
            self.answer("std", cursor=cursor)
        with self.assertRaisesRegex(ValueError, "stale"):
            find.page(find.inventory(self.raw + b" "), "json", cursor=cursor)
        for bad in (
            "",
            "0" + cursor,
            "-" + cursor,
            cursor[:-1],
            cursor + "0",
            "999." + cursor.split(".")[1],
        ):
            with self.assertRaisesRegex(ValueError, "cursor"):
                self.answer("json", cursor=bad)

    def test_refuse_damaged_inventory(self):
        obj = parse(self.raw)
        decl = obj["modules"][0]["declarations"]
        decl.append(decl[0])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            find.inventory(find.encode(obj))
        del decl[-1]
        decl[0]["effects"] = "fs.read"
        with self.assertRaisesRegex(ValueError, "metadata"):
            find.inventory(find.encode(obj))
        with self.assertRaisesRegex(ValueError, "duplicate"):
            find.inventory(b'{"schema":"v","schema":"v"}')

    def test_cli_stdout_is_atomic(self):
        for args in (
            ["strings has"],
            ["strings has", "--max-bytes", "256"],
            ["get", "--cursor", "bogus"],
        ):
            result = subprocess.run(
                [sys.executable, "-I", "-B", find.__file__, *args],
                capture_output=True,
                timeout=5,
            )
            if len(args) == 1:
                self.assertEqual(
                    (result.returncode, result.stdout, result.stderr),
                    (0, find.page(self.catalog, args[0]), b""),
                )
            else:
                self.assertEqual((result.returncode, result.stdout), (2, b""))
                self.assertTrue(result.stderr)

    @unittest.skipUnless(
        os.environ.get("SPX") and os.environ.get("TMPDIR"),
        "requires absolute SPX and TMPDIR",
    )
    def test_live_help(self):
        receipt = measure(Path(os.environ["SPX"]), Path(os.environ["TMPDIR"]))
        self.assertEqual(len(receipt["cases"]), len(CASES))
        self.assertGreater(
            receipt["all_help_bytes"],
            max(case["page_bytes"] for case in receipt["cases"]),
        )
