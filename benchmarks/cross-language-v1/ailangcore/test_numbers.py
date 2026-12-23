"""Replay the recorded comparison without running the SDK or a compiler."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import number_study as n  # noqa: E402
import quotients as q  # noqa: E402

s = n.s
ARCHIVE = "26b3b99bf3242a813ad498215befb3914d47e027400b522e6e9ef6342ea63be2"

# Drivers changed since the recording. The archive keeps the recorded digests.
LATER = {
    "benchmarks/cross-language-v1/ailangcore/quotients.py": "739c9d45d95c70f3a2128e6d4582e5f661afa93211241ce156aa7cce76b8a085",
}


def check_ai(rows, enc):
    expected = {name: (expr, value) for name, expr, value in n.programs()}
    s.require(set(rows) == set(expected), "programs")
    for key, (expr, value) in expected.items():
        row = rows[key]
        s.require(row["source"] == n.describe(n.ai_source(expr), enc), "source")
        s.require(
            row["build"]
            == dict(
                exit=0, stdout='Ok#ok1(type=string value="out/app.aibc1")\n', stderr=""
            )
            and row["artifact"]["bytes"] > 0,
            "build",
        )
        want = {mode: n.expected(value) for mode in ("nativeVM", "ai", "browser")}
        s.require(s.encode(row["runs"]) == s.encode(want), "typed output")


class Comparison(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.enc = {k: s.tiktoken.get_encoding(k) for k in s.ENCODINGS}

    def setUp(self):
        path = n.e.HERE / "numbers.json"
        self.assertEqual(s.pin(path), ARCHIVE)
        self.data = json.loads(path.read_bytes())

    def test_pins(self):
        tools = self.data["tools"]
        for path, digest in tools["drivers"].items():
            self.assertEqual(s.pin(n.e.ROOT / path), LATER.get(path, digest), path)
        self.assertEqual(tools["upstream"], s.UPSTREAM)
        self.assertEqual(tools["sdk"], s.SDK_SHA)
        inventory = self.data["inventory"]
        self.assertEqual(len(inventory["number"]["exports"]), 38)
        self.assertEqual(
            inventory["math"]["exports"], ["halfFloor", "divFloor", "subAbs"]
        )

    def test_manifest(self):
        row = "src/std/math.aos\tf\n"
        src = "  Let(name=f) {\n    Fn(params=n) {}\n  }\n  Export(name=f)\n"
        self.assertEqual(n.exports(row, src, "math"), ["f"])
        for tab, code in [
            (row + row, src),
            (row, src + src),
            (row, src.replace("Let", "Other")),
            (row.replace("\tf", "\tg"), src),
        ]:
            with self.assertRaises(ValueError):
                n.exports(tab, code, "math")

    def test_fraction_observations(self):
        rows = self.data["ailang"]
        self.assertEqual(len(rows), 29)
        check_ai(rows, self.enc)
        for func in ("round", "floor", "ceil", "truncate"):
            for a in (-7, 7):
                # Twice an integer must be even. Neither sign was rounded.
                for run in rows[f"{func}:{a}"]["runs"].values():
                    self.assertEqual(run["stdout"], f"Ok#ok1(type=int value={a})\n")
        for a, b in [(7, 2), (-7, 2), (7, -2), (-7, -2)]:
            for mode in ("nativeVM", "ai", "browser"):
                self.assertEqual(rows[f"div:{a}:{b}"]["runs"][mode]["stdout"], "")
                self.assertEqual(
                    rows[f"scaled:div:{a}:{b}"]["runs"][mode]["stdout"], n.e.ai(a)
                )

    def test_sdk_drift(self):
        rows = self.data["ailang"]
        for key in ("div:7:2", "floor:-7", "mod:7:0", "parse:+1"):
            run = rows[key]["runs"].pop("ai")
            with self.assertRaises(ValueError):
                check_ai(rows, self.enc)
            rows[key]["runs"]["ai"] = run
        rows["floor:7"]["runs"]["nativeVM"]["stdout"] = n.e.ai(6)
        with self.assertRaises(ValueError):
            check_ai(rows, self.enc)

    def test_truncation(self):
        rows = self.data["semaprax"]
        q.validate(rows, self.enc)
        for a, b in n.PAIRS:
            if b:
                div, rem = (rows[f"{op}:{a}:{b}"]["expected"] for op in ("div", "mod"))
                self.assertEqual(a, b * div + rem)
                self.assertLess(abs(rem), abs(b))
                self.assertGreaterEqual(a * rem, 0)
        for op, zero, overflow in (("div", 4, 5), ("mod", 6, 7)):
            self.assertEqual(rows[f"{op}:7:0"]["expected"], f"failure:{zero}")
            self.assertEqual(
                rows[f"{op}:{-(1 << 63)}:-1"]["expected"], f"failure:{overflow}"
            )

    def test_located_failures(self):
        rows = self.data["semaprax"]
        for op, a, b in (("div", 7, 0), ("mod", -(1 << 63), -1)):
            key = f"{op}:{a}:{b}"
            runs = q.located(op, a, b)
            q.validate({**rows, key: {**rows[key], "runs": runs}}, self.enc)
            runs["interpreter"]["stderr"] += "extra\n"
            with self.assertRaises(ValueError):
                q.validate({**rows, key: {**rows[key], "runs": runs}}, self.enc)

    def test_quotient_drift(self):
        rows = self.data["semaprax"]
        for key, field, change in [
            ("div:-7:2", "expected", -4),
            ("mod:7:0", "expected", "failure:4"),
            ("div:8:2", "source", {}),
            ("div:7:-2", "runs", {}),
            ("mod:-7:2", "artifacts", {}),
        ]:
            with self.assertRaises(ValueError):
                q.validate({**rows, key: {**rows[key], field: change}}, self.enc)

    def test_literal_entries(self):
        rows = self.data["text"]
        expected = {
            "count": (6, ["text.count"]),
            "width": (12, []),
            "octet": (240, ["text.byte"]),
            "repeat": (5, ["text.find"]),
            "prefix": (7, ["text.offset"]),
        }
        self.assertEqual(set(rows), set(expected))
        for key, (value, calls) in expected.items():
            row = rows[key]
            self.assertEqual(row["literal"]["calls"], calls)
            self.assertEqual(
                row["source"]["literal"], n.describe(n.literal_source(key), self.enc)
            )
            self.assertEqual(
                row["literal"]["runs"],
                {
                    k: dict(exit=0, stdout=f"{value}\n", stderr="")
                    for k in ("native", "interpreter", "wasm")
                },
            )
            for label in ("ailang", "oneLine"):
                self.assertEqual(
                    row[label]["runs"],
                    {k: n.expected(value) for k in ("nativeVM", "ai", "browser")},
                )
            self.assertEqual(
                row["source"]["oneLine"]["text"].split(),
                row["source"]["ailang"]["text"].split(),
            )

    def test_costs(self):
        fields = ("bytes", "o200k_base", "cl100k_base")
        rows = self.data["text"].values()
        for label, totals in [
            ("ailang", (896, 268, 273)),
            ("literal", (618, 206, 211)),
            ("previous", (1785, 678, 678)),
            ("oneLine", (796, 238, 243)),
        ]:
            entries = [r["source"][label] for r in rows]
            for entry in entries:
                self.assertEqual(entry, n.describe(entry["text"].encode(), self.enc))
            self.assertEqual(
                tuple(sum(item[f] for item in entries) for f in fields), totals
            )
        self.assertEqual(
            self.data["setup"],
            {k: s.costs(p.read_bytes(), self.enc) for k, p in n.setup().items()},
        )
        same = ["div:8:2"] + [f"mod:{a}:{b}" for a, b in n.PAIRS if b]
        for label, total in (("ailang", 264), ("semaprax", 150)):
            self.assertEqual(
                sum(self.data[label][key]["source"]["o200k_base"] for key in same),
                total,
            )


if __name__ == "__main__":
    unittest.main()
