import copy
import json
import unittest

import measure


class SiteCostTests(unittest.TestCase):
    def test_exact_utf8_offsets_and_declared_calls(self):
        for count in measure.SIZES:
            source, functions, calls, comment = measure.fixture(count)
            self.assertEqual(source[comment : comment + 4], "😀".encode())
            self.assertEqual(len(calls), count)
            for row in functions:
                self.assertEqual(
                    source[row["start"] : row["end"]].decode(), row["name"]
                )
            for row in calls:
                self.assertEqual(source[row["start"] : row["end"]], b"helper")
            self.assertGreater(functions[0]["start"], source.decode().index("helper"))

    def test_projection_controls_reject_wrong_sites_and_booleans(self):
        source, functions, calls, _ = measure.fixture(16)
        projection = measure.expected_projection(functions, calls, "symbols")
        report = {
            "schema": "semaprax.editor-buffer.v1",
            "operation": "symbols",
            "source_sha256": measure.sha(source),
            "projection": projection,
        }

        def raw(value):
            return json.dumps(value).encode() + b"\n"

        measure.validate(raw(report), source, "symbols", projection)
        for change in ("offset", "boolean", "identity", "source", "extra"):
            bad = copy.deepcopy(report)
            if change == "offset":
                bad["projection"]["calls"][-1]["start"] += 1
            if change == "boolean":
                bad["projection"]["calls"][0]["start"] = True
            if change == "identity":
                bad["projection"]["calls"][0]["target"] = "wrong"
            if change == "source":
                bad["source_sha256"] = measure.sha(b"wrong")
            if change == "extra":
                bad["unknown"] = 1
            with self.subTest(change=change), self.assertRaises(ValueError):
                measure.validate(raw(bad), source, "symbols", projection)

    def test_lookup_and_comment_expected_shapes(self):
        _, functions, calls, _ = measure.fixture(16)
        self.assertEqual(
            measure.expected_projection(functions, calls, "comment"), {"match": None}
        )
        self.assertEqual(
            measure.expected_projection(functions, calls, "declaration")["match"][
                "call"
            ],
            None,
        )
        self.assertEqual(
            measure.expected_projection(functions, calls, "first")["match"]["call"],
            calls[0],
        )
        self.assertEqual(
            measure.expected_projection(functions, calls, "last")["match"]["call"],
            calls[-1],
        )
        self.assertEqual(
            measure.expected_projection(functions, calls, "last")["match"]["uses"], 16
        )


if __name__ == "__main__":
    unittest.main()
