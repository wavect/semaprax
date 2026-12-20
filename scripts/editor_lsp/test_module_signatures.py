"""Synthetic signature and inlay controls on sealed review snapshots."""

import copy
from types import SimpleNamespace
import unittest

import module_signatures as sig
import modules
from positions import Index

A = b'@id("calc.add") fn add(left: i64, right: i64) -> i64 { left + right }\n@id("calc.bad") fn bad(x: Bytes) -> i64 { 0 }\n'
# The actual lexer only has // comments; use a string/comment to hide punctuation.
B = b'use function @id("calc.add") from calc as compute;\n@id("app.main") fn main()->i64 { compute(1, // ), fake(\n compute(2, 3)) }\n'
URIS = ["file:///a", "file:///b"]


def fixture():
    add = A.index(b"fn add")
    bad = A.index(b"fn bad")
    main = B.index(b"fn main")
    fnrows = [
        {
            "doc": 0,
            "id": "calc.add",
            "name": "add",
            "start": add,
            "end": A.index(b"\n"),
            "name_start": add + 3,
            "name_end": add + 6,
        },
        {
            "doc": 0,
            "id": "calc.bad",
            "name": "bad",
            "start": bad,
            "end": len(A) - 1,
            "name_start": bad + 3,
            "name_end": bad + 6,
        },
        {
            "doc": 1,
            "id": "app.main",
            "name": "main",
            "start": main,
            "end": len(B) - 1,
            "name_start": main + 3,
            "name_end": main + 7,
        },
    ]
    first = B.index(b"compute(1")
    second = B.index(b"compute(2")
    calls = [
        {
            "doc": 1,
            "caller": "app.main",
            "target": "calc.add",
            "name": "compute",
            "start": x,
            "end": x + 7,
        }
        for x in (first, second)
    ]
    return modules.Projection(
        {
            "functions": fnrows,
            "imports": [],
            "calls": calls,
            "references": [],
            "indirect": [],
        },
        [A, B],
    )


def docs():
    return {
        u: SimpleNamespace(source=s, version=i + 1, epoch=i + 4)
        for i, (u, s) in enumerate(zip(URIS, (A, B)))
    }


class SignatureTests(unittest.TestCase):
    def setUp(self):
        self.report = fixture()
        self.signatures = sig.signatures([A, B], self.report)
        self.docs = docs()

    def test_scalar_signature_and_unsupported_types(self):
        self.assertEqual(
            self.signatures["calc.add"], ([("left", "i64"), ("right", "i64")], "i64")
        )
        self.assertNotIn("calc.bad", self.signatures)
        sites = sig._sites([A, B], self.report, 1, self.signatures)
        self.assertEqual(len(sites), 2)
        self.assertEqual([len(s[3]) for s in sites], [2, 2])
        inner = B.index(b"compute(2") + len(b"compute(")
        self.assertEqual(sig.locate(sites, inner)[0][0]["start"], B.index(b"compute(2"))
        self.assertEqual(sig.locate(sites, inner)[1], 0)
        self.assertEqual(sig.locate(sites, B.index(b", 3"))[1], 1)

    def test_help_and_hints_alias_and_range(self):
        p = B.index(b"compute(2") + len(b"compute(")
        params = {"textDocument": {"uri": URIS[1]}, "position": Index(B).position(p)}
        answer = sig.answer(
            self.docs,
            self.report,
            "utf-16",
            URIS[1],
            "textDocument/signatureHelp",
            params,
        )
        self.assertEqual(
            answer["signatures"][0]["label"], "compute(left: i64, right: i64) -> i64"
        )
        self.assertEqual(answer["signatures"][0]["documentation"], "calc.add")
        self.assertEqual(answer["activeParameter"], 0)
        params = {"textDocument": {"uri": URIS[1]}, "range": Index(B).range(0, len(B))}
        hints = sig.answer(
            self.docs, self.report, "utf-16", URIS[1], "textDocument/inlayHint", params
        )
        self.assertEqual(
            [h["label"] for h in hints], ["left:", "right:", "left:", "right:"]
        )
        self.assertTrue(all(h["kind"] == 2 and h["paddingRight"] for h in hints))

    def test_empty_arguments_and_bad_position(self):
        a = b"fn clock() -> i64 { 1 }"
        b = b"fn main() -> i64 { clock(  ) }"
        call = b.index(b"clock")
        sources = [a, b]
        row = dict(
            doc=1,
            name="clock",
            start=call,
            end=call + 5,
            caller="app.main",
            target="lib.clock",
        )
        provider = dict(
            doc=0,
            id="lib.clock",
            name="clock",
            start=0,
            end=len(a),
            name_start=3,
            name_end=8,
        )
        report = modules.Projection(
            dict(
                functions=[provider],
                calls=[row],
                imports=[],
                references=[],
                indirect=[],
            ),
            sources,
        )
        signatures, by_doc = sig.inspect_calls(sources, report, [1])
        self.assertEqual(signatures, {"lib.clock": ([], "i64")})
        for offset in range(call + 5, call + 9):
            self.assertEqual(sig.locate(by_doc[1], offset), (by_doc[1][0], None))
        self.assertIsNone(sig.locate(by_doc[1], call + 9))
        self.assertIsNone(
            sig.answer(
                self.docs,
                self.report,
                "utf-16",
                URIS[1],
                "textDocument/signatureHelp",
                {
                    "textDocument": {"uri": URIS[1]},
                    "position": {"line": True, "character": 0},
                },
            )
        )

    def test_snapshot_and_forged_inputs_fail_closed(self):
        with self.assertRaises(ValueError):
            sig.signatures([A + b" ", B], self.report)
        broken = copy.deepcopy(self.report)
        broken["calls"][0]["start"] += 1
        with self.assertRaises(ValueError):
            sig.inspect_calls([A, B], broken, [1])
        with self.assertRaises(ValueError):
            sig.inspect_calls([A, B], self.report, [True])
        self.docs[URIS[1]].source += b" "
        self.assertIsNone(
            sig.answer(
                self.docs,
                self.report,
                "utf-16",
                URIS[1],
                "textDocument/signatureHelp",
                {
                    "textDocument": {"uri": URIS[1]},
                    "position": {"line": 0, "character": 0},
                },
            )
        )


if __name__ == "__main__":
    unittest.main()
