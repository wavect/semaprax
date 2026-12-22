"""Independent offline checks for the ordered-update measurements."""

from bisect import bisect_left
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import map_pair as m  # noqa: E402

s = m.s
PIN = "6e90c284db34afa7e4733bf4cd41e716c41bbd64093210a6852f1b8b900bcaef"


def count_search(length, rank, found, edge):
    # Rank is independent of the search under test. Count its path in a
    # half-open range, treating only the initial pivot as predicted.
    at = {0: length // 2, -1: 0, 1: length - 1}[edge]
    low, high, work = 0, length, 0
    while low < high:
        work += 1
        if at == rank and found:
            return work
        if at < rank:
            low = at + 1
        else:
            high = at
        at = (low + high) // 2
    if found or low != rank:
        raise AssertionError("invalid rank")
    return work


def model(order, n, adaptive):
    keys = []
    build = edge = 0
    for i in range(n):
        k = {"ordered": i, "reverse": n - 1 - i, "mixed": i * 7919 % n}[order]
        pos = bisect_left(keys, k)
        build += count_search(i, pos, False, edge)
        keys.insert(pos, k)
        if adaptive:
            edge = 1 if pos == i else (-1 if not pos else 0)
    if keys != list(range(n)):
        raise AssertionError("expected permutation")
    return dict(
        build=build,
        replace=count_search(n, n - 1, True, edge),
        get=count_search(n, n - 1, True, 0) + count_search(n, 0, False, 0),
        value=str(sum(keys) + sum(keys[:-1]) - 5),
    )


class Maps(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        p = m.e.HERE / "map_pair.json"
        if s.pin(p) != PIN:
            raise AssertionError("paired archive drift")
        cls.data = json.loads(p.read_bytes())
        cls.sdk = json.loads((m.e.HERE / "maps.json").read_bytes())

    def test_artifacts(self):
        for path, sha in self.data["tools"]["drivers"].items():
            self.assertEqual(s.pin(m.e.HERE / path), sha, path)
        self.assertEqual(s.pin(m.e.HERE / "maps.json"), m.AI_PIN)
        self.assertNotEqual(
            self.data["tools"]["baseline"], self.data["tools"]["compiler"]
        )

    def test_shared_results(self):
        pairs = self.data["pairs"]
        self.assertEqual(set(pairs), set(m.ai.CASES))
        for key, row in pairs.items():
            value = m.ai.CASES[key][-1]
            self.assertEqual(row["expected"], value)
            self.assertEqual(self.sdk["cases"][key]["expected"], value)
            self.assertEqual(
                row["runs"],
                {
                    k: dict(exit=0, stdout=f"{value}\n", stderr="")
                    for k in ("native", "web", "interpreter")
                },
            )
            self.assertEqual(
                self.sdk["cases"][key]["runs"],
                {
                    k: dict(exit=value % 256, stdout=m.e.ai(value), stderr="")
                    for k in ("nativeVM", "wasi", "emscripten")
                },
            )

    def test_entry_cost(self):
        enc = {k: s.tiktoken.get_encoding(k) for k in s.ENCODINGS}
        for data, source, totals in (
            (self.data["pairs"], m.entry, (2547, 855, 855)),
            (self.sdk["cases"], m.ai.source, (5255, 1464, 1460)),
        ):
            for name in m.ai.CASES:
                raw = source(name)
                self.assertEqual(
                    dict(text=raw.decode(), **s.costs(raw, enc)), data[name]["source"]
                )
            self.assertEqual(
                tuple(
                    sum(data[k]["source"][field] for k in m.ai.CASES)
                    for field in ("bytes", *s.ENCODINGS)
                ),
                totals,
            )

    def test_capacity(self):
        row = self.data["limit"]
        status = row["interpreter"]["status"]
        self.assertEqual((status["domain_id"], status["code"]), ("semaprax.map.v2", 3))
        self.assertEqual(row["native"]["exit"], 73)
        self.assertEqual(row["native"]["stdout"], "")
        self.assertIn("semaprax.map.v2/3", row["native"]["stderr"])
        self.assertEqual(row["web"]["stdout"], "semaprax.map.v2/3\n")

    def test_measured_searches(self):
        self.assertEqual(
            set(self.data["work"]),
            {f"{order}:{n}" for order, ns in m.SIZES.items() for n in ns},
        )
        for label, pair in self.data["work"].items():
            order, size = label.split(":")
            n = int(size)
            self.assertEqual(pair["source"], s.digest(m.bulk(order, n)))
            self.assertEqual(pair["before"]["graph"], pair["after"]["graph"])
            self.assertEqual(
                pair["before"]["artifacts"]["web/app.wasm"],
                pair["after"]["artifacts"]["web/app.wasm"],
            )
            for side in ("before", "after"):
                row = pair[side]
                expected = model(order, n, side == "after")
                self.assertEqual(row["work"], expected, label)
                self.assertEqual(
                    row["native"],
                    dict(exit=0, stdout=expected["value"] + "\n", stderr=""),
                )
                if n == 1000:
                    self.assertEqual(row["interpreter"], row["native"])
            m.validate_work(order, n, pair["before"]["work"], pair["after"]["work"])

    def test_reject_regressions(self):
        for label, pair in self.data["work"].items():
            order, size = label.split(":")
            for field in ("build", "get", "replace"):
                with self.assertRaises(ValueError):
                    m.validate_work(
                        order,
                        int(size),
                        pair["before"]["work"],
                        {**pair["after"]["work"], field: 10**9},
                    )


if __name__ == "__main__":
    unittest.main()
