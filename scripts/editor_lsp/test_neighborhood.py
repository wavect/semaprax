"""Pure compact neighborhood framing and hostile-inventory checks."""

import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from neighborhood import encode
from projection import digest

SOURCE = (
    b"fn first() { second(); first(); }\nfn second() { first(); }\nfn third() { 0 }\n"
)


def fixture():
    def function(ident, name):
        start = SOURCE.index(b"fn " + name.encode()) + 3
        return {"id": ident, "name": name, "start": start, "end": start + len(name)}

    first_call = SOURCE.index(b"second()")
    self_call = SOURCE.index(b"first()", 5)
    incoming = SOURCE.index(b"first()", self_call + 1)
    return {
        "functions": [
            function("id.first", "first"),
            function("id.second", "second"),
            function("id.third", "third"),
        ],
        "calls": [
            {
                "caller": "id.first",
                "target": "id.second",
                "start": first_call,
                "end": first_call + 6,
            },
            {
                "caller": "id.first",
                "target": "id.first",
                "start": self_call,
                "end": self_call + 5,
            },
            {
                "caller": "id.second",
                "target": "id.first",
                "start": incoming,
                "end": incoming + 5,
            },
        ],
    }


class NeighborhoodTests(unittest.TestCase):
    @unittest.skipUnless(os.environ.get("SPX"), "SPX required")
    def test_stdin_one_shot_with_exact_budget(self):
        source = b'module probe; @id("a") fn work()->i64 {1} @id("b") fn main()->i64 {work()+work()}'
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as scratch:
            args = [
                sys.executable,
                "-I",
                "-B",
                str(Path(__file__).with_name("neighborhood.py")),
                "--compiler",
                os.environ["SPX"],
                "--scratch",
                scratch,
                "--id",
                "a",
                "--max-bytes",
            ]
            raw = subprocess.check_output([*args, "4096"], input=source)
            self.assertEqual(
                raw, subprocess.check_output([*args, str(len(raw))], input=source)
            )
            _, sha, funcs, edges = json.loads(raw)
            self.assertEqual(sha, digest(source))
            self.assertEqual([f[0] for f in funcs], ["a", "b"])
            self.assertEqual([e[:2] for e in edges], [[1, 0], [1, 0]])
            for data, cap in (
                (source, len(raw) - 1),
                (source.replace(b'"a"', b'"c"'), 4096),
            ):
                out = subprocess.run([*args, str(cap)], input=data, capture_output=True)
                self.assertEqual((out.returncode, out.stdout), (1, b""))

    def test_exact_indexes_and_self_call(self):
        report = fixture()
        raw = encode(SOURCE, report, "id.first", 4096)
        self.assertTrue(raw.endswith(b"\n"))
        schema, source, nodes, calls = json.loads(raw)
        self.assertEqual(schema, "semaprax.compact-call-neighborhood.v1")
        self.assertEqual(source, digest(SOURCE))
        self.assertEqual([row[0] for row in nodes], ["id.first", "id.second"])
        self.assertEqual([row[:2] for row in calls], [[0, 1], [0, 0], [1, 0]])
        self.assertEqual(len(calls), 3)
        self.assertEqual(encode(SOURCE, report, "id.first", len(raw)), raw)
        with self.assertRaises(ValueError):
            encode(SOURCE, report, "id.first", len(raw) - 1)

    def test_neighbors_source_order_and_isolated_function(self):
        data = json.loads(encode(SOURCE, fixture(), "id.second", 4096))
        self.assertEqual([r[0] for r in data[2]], ["id.second", "id.first"])
        isolated = json.loads(encode(SOURCE, fixture(), "id.third", 4096))
        self.assertEqual(len(isolated[2]), 1)
        self.assertEqual(isolated[3], [])

    def test_bad_inventory_and_bounds_refused(self):
        for change in ("unknown", "site", "overlap", "identity", "bool"):
            report = copy.deepcopy(fixture())
            ident = "id.first"
            if change == "unknown":
                ident = "missing"
            if change == "site":
                report["calls"][0]["target"] = "missing"
            if change == "overlap":
                report["calls"].append(copy.deepcopy(report["calls"][0]))
            if change == "identity":
                report["functions"][1]["id"] = report["functions"][0]["id"]
            if change == "bool":
                report["calls"][0]["start"] = True
            with self.assertRaises(ValueError):
                encode(SOURCE, report, ident, 4096)
        for budget in (True, 0, (4 << 20) + 1):
            with self.assertRaises(ValueError):
                encode(SOURCE, fixture(), "id.first", budget)
        with self.assertRaises(ValueError):
            encode(b"\xff", fixture(), "id.first", 4096)


if __name__ == "__main__":
    unittest.main()
