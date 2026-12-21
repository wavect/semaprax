"""Independent selection and hostile replay checks for the structural corpus."""

from copy import deepcopy
import json
from pathlib import Path
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import replay  # noqa: E402


class Replay(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.raw = replay.REPORT.read_bytes()
        cls.report = json.loads(cls.raw)

    def test_inventory(self):
        independent = {}
        other = 0
        files = list((HERE / "upstream/validation/tests").glob("*.json"))
        self.assertEqual(len(files), 7)
        for file in files:
            for i, group in enumerate(json.loads(file.read_bytes())["tests"]):
                if group.get("compatibility") not in (
                    None,
                    "3",
                    "4",
                    "6",
                    "2019",
                    "2020",
                ):
                    other += len(group["tests"])
                    continue
                independent[f"{file.stem}/{i}"] = [t["valid"] for t in group["tests"]]
        self.assertEqual(other, 80)
        records = self.report["groups"]
        self.assertEqual(set(records), set(independent))
        for key, row in records.items():
            self.assertEqual(row["expected"], independent[key])
            self.assertEqual([x == 0 for x in row["codes"]], independent[key])
        self.assertEqual(
            replay.check(self.raw)["counts"],
            dict(groups=68, instances=301, valid=142, invalid=159),
        )

    def test_lossless_numbers(self):
        data = (
            b'{"large":9007199254740993.0,"tiny":0.00000000000000000000001,"zero":-0}'
        )
        self.assertEqual(
            replay.render(
                json.loads(data, parse_float=replay.Number, parse_int=replay.Number)
            ).encode(),
            data,
        )
        schema, values = [], []
        for _, raw, cases, _ in replay.batches():
            schema.append(raw)
            values.extend(cases)
        self.assertIn(b"0.123456789", b"".join(schema))
        self.assertIn(b"8.75000000000001", b"".join(values))
        self.assertEqual(len(values), 301)

    def test_reject_modified_receipts(self):
        for mutation in (
            "missing",
            "changed",
            "malformed",
            "limit",
            "batch",
            "total",
            "source",
        ):
            doc = deepcopy(self.report)
            test = doc["groups"]["const/0"]
            if mutation == "missing":
                del doc["groups"]["type/0"]
            elif mutation == "changed":
                test["codes"][0] = 3 if test["codes"][0] == 0 else 0
            elif mutation == "malformed":
                test["codes"][0] = 1
            elif mutation == "limit":
                test["codes"][0] = 2
            elif mutation == "batch":
                test["batch"] = 5
            elif mutation == "total":
                doc["counts"]["valid"] += 1
            else:
                doc["files"] = "0" * 64
            with (
                self.subTest(mutation=mutation),
                self.assertRaises((ValueError, KeyError)),
            ):
                replay.check(replay.encode(doc))

    def test_fixture_integrity(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            (root / "LICENSE").write_bytes((HERE / "upstream/LICENSE").read_bytes())
            path = root / "validation/tests/const.json"
            path.parent.mkdir(parents=True)
            path.write_bytes(b"{}")
            with self.assertRaisesRegex(ValueError, "const.json"):
                list(replay.groups(root))

    def test_no_passing_on_refusal(self):
        with self.assertRaises(ValueError):
            replay.measure(lambda i, raw, values: [2] * len(values), 0)
