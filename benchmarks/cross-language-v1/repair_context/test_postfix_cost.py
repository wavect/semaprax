import json
import unittest
from copy import deepcopy

from common import CheckedFailure
from postfix_cost import check_trace
from postfix_trace import trace
from test_postfix_trace import SOURCE, GENERATED


def wire(doc):
    return json.dumps(doc, separators=(",", ":")).encode() + b"\n"


class CostControls(unittest.TestCase):
    def test_complete_and_selected(self):
        for selected in (None, 0, 1, 2):
            doc = trace(SOURCE, GENERATED, selected)
            self.assertEqual(check_trace(wire(doc), SOURCE, GENERATED, selected), doc)

    def test_reject_corrupt_evidence(self):
        good = trace(SOURCE, GENERATED, 2)
        for field, value in [
            ("binding", "0" * 64),
            ("total", 2),
            ("selected", 0),
            ("schema", "wrong"),
        ]:
            doc = dict(good, **{field: value})
            with self.subTest(field=field), self.assertRaises(CheckedFailure):
                check_trace(wire(doc), SOURCE, GENERATED, 2)
        for rows in [
            [],
            good["rows"][:-1],
            list(reversed(good["rows"])),
            good["rows"] + good["rows"][:1],
        ]:
            with self.assertRaises(CheckedFailure):
                check_trace(wire(dict(good, rows=rows)), SOURCE, GENERATED, 2)
        doc = deepcopy(good)
        doc["rows"][2][3] = [1, 0]
        with self.assertRaises(CheckedFailure):
            check_trace(wire(doc), SOURCE, GENERATED, 2)

    def test_framing_and_duplicate_keys(self):
        doc = trace(SOURCE, GENERATED, 1)
        response = wire(doc)
        for bad in (
            response[:-1],
            response + response,
            response.replace(b'"total":3', b'"total":3,"total":3'),
        ):
            with self.assertRaises(CheckedFailure):
                check_trace(bad, SOURCE, GENERATED, 1)


if __name__ == "__main__":
    unittest.main()
