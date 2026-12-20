import json
import unittest
from copy import deepcopy

from common import CheckedFailure, Completed
from diagnostic_cost import RUNS, SCHEMA, binding, decode, replay, unpack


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
                dict(
                    self.page,
                    offset=i,
                    next=None if i else 1,
                    rows=[self.page["rows"][i]],
                )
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
                for data in [
                    wire[:-1],
                    wire + wire,
                    b" " * 32768 + wire,
                    b'{"total":2,' + wire[1:],
                ]
            ),
        ]:
            with self.assertRaises(CheckedFailure):
                self.check(response)
        with self.assertRaises(CheckedFailure):
            replay(b"new", self.legacy, None, 2, lambda _: result(self.page))


class Runs(unittest.TestCase):
    def setUp(self):
        self.row = [0, 0, "error", 1, None, [7, 9, 20, 23], None, 3, [-1, -2, -4, -4]]

    def test_signed_stride_and_identical_locations(self):
        rows = unpack([self.row])
        self.assertEqual(rows[2][5], [5, 5, 12, 15])
        self.assertEqual([row[0] for row in rows], [0, 1, 2])
        self.row[-1] = [0] * 4
        self.assertEqual(unpack([self.row])[2][5], [7, 9, 20, 23])
        self.row[5] = self.row[-1] = None
        self.assertIsNone(unpack([self.row])[2][5])

    def test_bad_counts_types_and_invalid_locations(self):
        for slot, bad in [
            (0, True),
            (7, 4097),
            (7, 2),
            (7, True),
            (7, 3.0),
            (8, None),
            (8, [1]),
            (8, [False, 0, 0, 0]),
            (8, [0, 0, -11, 0]),
            (8, [0, 0, 0, -2]),
            (8, [-4, 0, 0, 0]),
            (5, None),
            (5, [3, 5, 2.0, 9]),
        ]:
            with self.subTest(slot=slot, bad=bad), self.assertRaises(CheckedFailure):
                changed = self.row.copy()
                changed[slot] = bad
                unpack([changed])
        with self.assertRaises(CheckedFailure):
            unpack([self.row[:7] + [4096, [0] * 4], self.row[:7]])

    def test_numbered_messages(self):
        self.row[3] = [1, 9, 2]
        rows = unpack([self.row])
        strings = ["SPX-X", "unknown π", " value"]
        actual = list(decode(strings, rows, runs=True))
        self.assertEqual(
            [d["message"] for _, d in actual],
            ["unknown π9 value", "unknown π10 value", "unknown π11 value"],
        )
        with self.assertRaises(CheckedFailure):
            list(decode(strings, rows))
        for bad in (["SPX-X", "f0", ""], ["SPX-X", "f", "1a"]):
            with self.assertRaises(CheckedFailure):
                list(decode(bad, rows, runs=True))
        with self.assertRaises(CheckedFailure):
            unpack([self.row[:7]])
        for msg in ([1, True, 2], [1, -1, 2], [1, 2**32 - 2, 2], [1, 9]):
            self.row[3] = msg
            with self.assertRaises(CheckedFailure):
                unpack([self.row])

    def test_digest_and_expanded_rows_are_both_checked(self):
        item = {
            "code": "SPX-X",
            "message": "π",
            "severity": "error",
            "path": None,
            "help": None,
            "location": None,
        }
        legacy = Completed(1, result(item).stdout * 3, b"")
        self.row[5] = self.row[-1] = None
        page = {
            "schema": RUNS,
            "report": binding(b"src", None, None, legacy.stdout, RUNS),
            "revision": None,
            "total": 3,
            "counts": {"SPX-X": 3},
            "matched": 3,
            "offset": 0,
            "next": None,
            "strings": ["SPX-X", "π"],
            "rows": [self.row],
        }

        def read(doc):
            return replay(b"src", legacy, None, 4096, lambda _: result(doc), runs=True)

        self.assertEqual(read(page), [result(page).stdout])
        with self.assertRaises(CheckedFailure):
            read(dict(page, report=binding(b"src", None, None, legacy.stdout)))
        self.row[0] = 1
        with self.assertRaises(CheckedFailure):
            read(page)


class ArchivedRuns(unittest.TestCase):
    def setUp(self):
        from pathlib import Path
        from common import PINNED_TOKENIZERS, strict_json

        self.archive = strict_json(
            Path(__file__).with_name("diagnostic-run-cost.json").read_bytes(), "archive"
        )
        self.byte_result = deepcopy(self.archive)
        self.byte_result["tokenizers"] = {}
        for case in self.byte_result["cases"]:
            for key in ("json", "page128", "page4", "complete", "selected"):
                if key in case:
                    for token in PINNED_TOKENIZERS:
                        case[key].pop(token)

    def test_archived_bytes_and_full_counts(self):
        from diagnostic_runs import compare_archive

        self.assertTrue(compare_archive(self.byte_result, self.archive, True))
        self.assertTrue(compare_archive(self.archive, self.archive))
        with self.assertRaises(CheckedFailure):
            compare_archive(self.byte_result, self.archive)

    def test_refuses_missing_stale_or_altered_records(self):
        from diagnostic_runs import compare_archive

        mutations = []
        for index, key, value in [
            (0, "source", "sha256:" + "0" * 64),
            (1, "diagnostics", 123),
            (1, "diagnostics", True),
            (2, "runs", 999),
            (3, "grouped", 999),
            (4, "selection_count", 999),
        ]:
            altered = deepcopy(self.byte_result)
            altered["cases"][index][key] = value
            mutations.append(altered)
        for field, value in [
            ("wire", "sha256:" + "0" * 64),
            ("calls", 0),
            ("bytes", True),
        ]:
            altered = deepcopy(self.byte_result)
            altered["cases"][5]["complete"][field] = value
            mutations.append(altered)
        altered = deepcopy(self.byte_result)
        altered["cases"].pop()
        mutations.append(altered)
        altered = deepcopy(self.byte_result)
        altered["cases"][7]["selected"]["extra"] = 1
        mutations.append(altered)
        for result in mutations:
            with self.subTest(result=result), self.assertRaises(CheckedFailure):
                compare_archive(result, self.archive, True)
        altered = deepcopy(self.archive)
        altered["cases"][0]["json"]["o200k_base"] += 1
        with self.assertRaises(CheckedFailure):
            compare_archive(altered, self.archive)


if __name__ == "__main__":
    unittest.main()
