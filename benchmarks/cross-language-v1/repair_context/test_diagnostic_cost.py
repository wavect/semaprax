import json
import unittest
from copy import deepcopy

from common import CheckedFailure, Completed
from diagnostic_cost import SCHEMA, binding, replay


def result(doc):
    return Completed(1, json.dumps(doc).encode() + b"\n", b"")


class Replay(unittest.TestCase):
    def setUp(self):
        item = {
            "code": "SPX-X",
            "message": "π",
            "severity": "error",
            "path": None,
            "help": "fix",
            "location": {"line": 2, "column": 3, "start": 5, "end": 7},
        }
        self.legacy = Completed(1, result(item).stdout * 2, b"")
        self.page = {
            "schema": SCHEMA,
            "report": binding(b"src", None, None, self.legacy.stdout),
            "revision": None,
            "total": 2,
            "counts": {"SPX-X": 2},
            "matched": 2,
            "offset": 0,
            "next": None,
            "strings": ["SPX-X", "π", "fix"],
            "rows": [[i, 0, "error", 1, None, [2, 3, 5, 7], 2] for i in range(2)],
        }

    def check(self, response):
        return replay(b"src", self.legacy, None, 2, lambda _: response)

    def test_duplicates_and_continuation(self):
        self.assertEqual(self.check(result(self.page)), [result(self.page).stdout])

        def fetch(cursor):
            if cursor:
                self.assertEqual(cursor, self.page["report"] + ":1")
            i = int(bool(cursor))
            return result(
                dict(self.page, offset=i, next=None if i else 1, rows=[self.page["rows"][i]])
            )

        self.assertEqual(len(replay(b"src", self.legacy, None, 1, fetch)), 2)

    def test_reject_corruption(self):
        a, b = self.page["rows"]
        for change in (
            {"rows": []},
            {"rows": [a]},
            {"rows": [a, a]},
            {"rows": [b, a]},
            {"rows": [a, b, b]},
            {"total": 3},
            {"counts": {}},
            {"report": "0" * 64},
            {"offset": False},
            {"matched": 1},
            {"next": 2},
            {"revision": "x"},
            {"extra": 1},
            {"strings": ["SPX-X", "π", "wrong"]},
            {"strings": ["SPX-X", "π", "fix", "unused"]},
        ):
            with self.subTest(change=change), self.assertRaises(CheckedFailure):
                self.check(result(dict(self.page, **change)))
        for idx, value in enumerate((True, -1, "warning", 9, False, [2, 3, 5], None)):
            page = deepcopy(self.page)
            page["rows"][1][idx] = value
            with self.subTest(idx=idx), self.assertRaises(CheckedFailure):
                self.check(result(page))

    def test_reject_framing_status_and_stale_input(self):
        wire = result(self.page).stdout
        for response in [
            Completed(0, wire, b""),
            Completed(1, wire, b"err"),
            *(
                Completed(1, data, b"")
                for data in [wire[:-1], wire + wire, b" " * 32768 + wire, b'{"total":2,' + wire[1:]]
            ),
        ]:
            with self.assertRaises(CheckedFailure):
                self.check(response)
        with self.assertRaises(CheckedFailure):
            replay(b"new", self.legacy, None, 2, lambda _: result(self.page))


if __name__ == "__main__":
    unittest.main()
