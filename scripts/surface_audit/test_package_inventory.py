from copy import deepcopy
from datetime import date
import subprocess
import sys
import unittest

from audit import CATALOG, parse
import package_inventory as inv

TODAY = date(2027, 1, 1)


def record(name="acme-csv", owner="acme", pin="a"):
    """A synthetic registration. None of these packages exist."""
    repository = "https://example.invalid/" + owner + "/" + name
    return {
        "name": name,
        "origin": "independent",
        "version": "1.0.0",
        "maintainer": owner,
        "license": "MIT OR Apache-2.0",
        "source": {
            "repository": repository,
            "revision": pin * 40,
            "sha256": "sha256:" + pin * 64,
        },
        "compiler": "0.15.0",
        "targets": ["core-wasm", "interpreter"],
        "capabilities": {"status": "declared", "names": ["fs.read"]},
        "docs": repository + "/docs",
        "last_consumer_check": None,
        "maintenance": "active",
        "consent": {
            "granted_by": owner,
            "scopes": ["exercise", "listing"],
            "revision": pin * 40,
            "evidence": repository + "/issues/1",
            "granted": "2026-12-01",
            "expires": "2027-06-01",
        },
    }


def check():
    return {
        "date": "2026-12-20",
        "compiler_revision": "c" * 40,
        "consumer": "https://example.invalid/other/app",
        "evidence": "https://example.invalid/other/app/runs/1",
    }


def load(*records, today=TODAY):
    document = {
        "schema": "semaprax.package-registrations.v1",
        "packages": list(records),
    }
    return inv.inventory(inv.encode(document), today)


class CommittedInventory(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.catalog = inv.inventory()
        cls.modules = parse(CATALOG.read_bytes())["modules"]

    def test_no_independent_packages_yet(self):
        reply = inv.search(self.catalog, origin="independent")
        self.assertEqual((reply["matches"], reply["rows"]), (0, []))
        counts = reply["summary"]
        self.assertEqual(
            counts["packages_by_origin"],
            {
                "first-party": len({m["package"] for m in self.modules}),
                "independent": 0,
                "mirror": 0,
                "fixture": 0,
                "example": 0,
            },
        )
        self.assertEqual(counts["independent_maintainers"], 0)
        self.assertEqual(reply["withheld_without_current_consent"], 0)

    def test_every_catalog_module_is_listed_once(self):
        listed = [m for row in self.catalog[0] for m in row["modules"]]
        self.assertEqual(sorted(listed), sorted(m["module"] for m in self.modules))

    def test_real_search(self):
        (csv,) = inv.search(self.catalog, "csv")["rows"]
        self.assertEqual(csv["modules"], ["std.data.csv", "std.data.csv.decode"])
        self.assertEqual((csv["version"], csv["license"]), ("0.1.0", "Apache-2.0"))
        self.assertIsNone(csv["last_consumer_check"])
        (core,) = inv.search(self.catalog, "std.core")["rows"]
        self.assertIsNone(core["version"])
        env = inv.search(self.catalog, capability="process.environment.read")
        self.assertIn("std.env", [row["name"] for row in env["rows"]])
        pure = inv.search(self.catalog, capability="none", limit=50)["rows"]
        self.assertNotIn("std.env", [row["name"] for row in pure])

    def test_paging(self):
        seen, offset = [], 0
        while offset is not None:
            reply = inv.search(self.catalog, limit=7, offset=offset)
            seen += reply["rows"]
            offset = reply["next"]
        self.assertEqual(seen, self.catalog[0])

    def test_bad_selectors(self):
        for options in (
            {"query": "\t"},
            {"origin": "third-party"},
            {"target": "absent"},
            {"limit": 0},
            {"limit": 51},
            {"offset": -1},
            {"offset": 10000},
        ):
            with self.subTest(options), self.assertRaises(ValueError):
                inv.search(self.catalog, **options)

    def test_cli(self):
        for args, status in ((["csv"], 0), (["csv", "--limit", "0"], 2)):
            result = subprocess.run(
                [sys.executable, "-I", "-B", inv.__file__, *args],
                capture_output=True,
                timeout=10,
            )
            self.assertEqual(result.returncode, status, result.stderr)
            if status:
                self.assertEqual(result.stdout, b"")
                self.assertIn(b"invalid limit", result.stderr)
            else:
                self.assertEqual(parse(result.stdout)["matches"], 1)


class Registrations(unittest.TestCase):
    def refused(self, message, *records):
        with self.assertRaisesRegex(ValueError, message):
            load(*records)

    def test_origins_are_counted_apart(self):
        rows = [record(), record("beta-log", "beta", "b")]
        rows[0]["last_consumer_check"] = check()
        for origin, pin in (("mirror", "d"), ("fixture", "e"), ("example", "f")):
            rows.append(record("copy-" + origin, "gamma", pin))
            rows[-1]["origin"] = origin
        newer = record(pin="9")
        newer["version"] = "1.10.0"
        rows.append(newer)
        reply = inv.search(load(*rows), "acme csv")
        self.assertEqual([r["version"] for r in reply["rows"]], ["1.0.0", "1.10.0"])
        counts = reply["summary"]
        by_origin = counts["packages_by_origin"]
        self.assertEqual(by_origin["independent"], 2)
        self.assertEqual([by_origin[o] for o in inv.REGISTERED[1:]], [1, 1, 1])
        self.assertEqual(counts["independent_maintainers"], 2)
        self.assertEqual(counts["independent_with_consumer_check"], 1)

    def test_unknown_capabilities_are_not_none(self):
        row = record()
        row["capabilities"] = {"status": "unknown", "names": []}
        found = inv.search(load(row), "acme", capability="none")
        self.assertEqual(found["matches"], 0)

    def test_consent_window(self):
        for today, listed in (
            (date(2026, 11, 30), 0),
            (date(2026, 12, 1), 1),
            (date(2027, 5, 31), 1),
            (date(2027, 6, 1), 0),
        ):
            reply = inv.search(load(record(), today=today), origin="independent")
            self.assertEqual(reply["matches"], listed)
            self.assertEqual(reply["withheld_without_current_consent"], 1 - listed)
            self.assertEqual(reply["summary"]["independent_maintainers"], listed)

    def test_duplicates_and_conflicts(self):
        self.refused("duplicate package release", record(), record())
        other_owner = record(pin="b")
        other_owner["maintainer"] = other_owner["consent"]["granted_by"] = "beta"
        self.refused("conflicting package name", record(), other_owner)
        self.refused(
            "duplicate source pin", record(), record("beta-csv", "beta", "a")
        )

    def test_invalid_records(self):
        cases = (
            ("reserved package name", ("name",), "std.csv"),
            ("package origin", ("origin",), "first-party"),
            ("license", ("license",), "NOASSERTION"),
            ("source revision", ("source", "revision"), "main"),
            ("source digest", ("source", "sha256"), None),
            ("source repository", ("source", "repository"), "http://a.invalid/x"),
            ("source repository", ("source", "repository"), "https://bad..invalid/x"),
            ("source repository", ("source", "repository"), "https://example.invalid/a%2fb"),
            ("unknown target", ("targets",), ["zos"]),
            ("sorted and unique", ("targets",), ["core-wasm", "core-wasm"]),
            ("capability status", ("capabilities", "status"), "unknown"),
            ("maintenance status", ("maintenance",), "unknown"),
            ("consent grantor", ("consent", "granted_by"), "someone"),
            ("consent revision", ("consent", "revision"), "b" * 40),
            ("listing consent", ("consent", "scopes"), ["exercise"]),
            ("consent period", ("consent", "expires"), "2028-06-01"),
            ("consent period", ("consent", "expires"), "2026-12-01"),
            ("consent fields", ("consent",), None),
        )
        for message, path, value in cases:
            row = deepcopy(record())
            parent = row
            for key in path[:-1]:
                parent = parent[key]
            parent[path[-1]] = value
            with self.subTest(path=path, value=value):
                self.refused(message, row)
        extra = record()
        extra["rating"] = 5
        self.refused("package fields", extra)

    def test_first_party_is_never_independent(self):
        self.refused("cannot be independent", record(owner="wavect"))
        row = record()
        row["source"]["repository"] = "https://github.com/Wavect/semaprax"
        self.refused("cannot be independent", row)

    def test_consumer_check_limits(self):
        for message, key, value in (
            ("future check", "date", "2027-01-02"),
            ("own consumer", "consumer", record()["source"]["repository"] + "/app"),
            ("compiler revision", "compiler_revision", "0.15.0"),
        ):
            row = record()
            row["last_consumer_check"] = {**check(), key: value}
            self.refused(message, row)
        row = record()
        row["last_consumer_check"] = {**check(), "date": "2026-11-30"}
        self.refused("consumer check outside consent", row)
        row = record()
        row["last_consumer_check"] = check()
        row["consent"]["scopes"] = ["listing"]
        self.refused("exercise consent", row)


if __name__ == "__main__":
    unittest.main()
