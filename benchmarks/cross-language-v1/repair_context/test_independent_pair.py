import unittest
from independent_pair import accepted_corpus, cases, new_summary, update_summary
from postfix_oracle import evaluate


class Counter:
    def count(self, data, encoding):
        return len(data)


class Comparison(unittest.TestCase):
    def test_inventory_and_boundary(self):
        entries = cases()
        self.assertEqual(len({s for _, s, _ in entries}), len(entries))
        self.assertEqual(len(accepted_corpus()), 356)
        self.assertEqual([x[0] for x in entries[-2:]], ["noncorpus-size-511", "noncorpus-size-512"])
        for _, source, answer in entries:
            self.assertEqual(evaluate(source)[-1]["value"], answer)
        for name, source, _ in entries[-2:]:
            tokens = [r["token"] for r in evaluate(source)]
            size = 336 + sum(
                7 if t.isdigit() else 3 if t == "~" else 6 if t == "*" else 5 for t in tokens
            )
            self.assertEqual(size, int(name[-3:]))

    def test_scores(self):
        totals = new_summary()
        for a, b in ((b"a", b"ab"), (b"aa", b"b"), (b"a", b"b")):
            update_summary(totals, Counter(), "minimal", a, b)
        for scores in totals.values():
            row = scores["minimal"]
            self.assertEqual((row["win"], row["loss"], row["tie"]), (1, 1, 1))
            self.assertEqual((row["semaprax"], row["rattle"]), (4, 4))


if __name__ == "__main__":
    unittest.main()
