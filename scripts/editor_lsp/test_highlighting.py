import copy
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest

sys.path.insert(0, str(Path(__file__).parent))
import highlighting
from positions import Index

URI = "file:///unsaved.spx"
SOURCE = "// 😀\nfn score() { score() }\n".encode()


def document(source=SOURCE, epoch=1, version=1):
    start = source.index(b"score")
    call = source.index(b"score", start + 1)
    decl = {
        "id": "probe.score",
        "name": "score",
        "kind": "function",
        "start": start - 3,
        "end": len(source) - 1,
        "name_start": start,
        "name_end": start + 5,
        "children": [],
    }
    sites = {
        "functions": [
            {"id": "probe.score", "name": "score", "start": start, "end": start + 5}
        ],
        "calls": [
            {
                "caller": "probe.score",
                "target": "probe.score",
                "start": call,
                "end": call + 5,
            }
        ],
    }
    return SimpleNamespace(
        source=source,
        epoch=epoch,
        version=version,
        outline=[decl],
        sites=sites,
        tokens=None,
        previous_tokens=None,
    )


def request(doc, method, params=None, encoding="utf-16"):
    return highlighting.answer(
        doc,
        URI,
        encoding,
        "textDocument/semanticTokens/" + method,
        {"textDocument": {"uri": URI}, **(params or {})},
    )


def replay(old, edits):
    result = list(old)
    for edit in reversed(edits):
        start = edit["start"]
        result[start : start + edit["deleteCount"]] = edit.get("data", [])
    return result


class HighlightingTests(unittest.TestCase):
    def test_integer_deltas_replay_and_bound_sparse_replacements(self):
        from random import Random
        from wire import compact

        old = [0, 3, 5, 0, 1] * 512
        changed = old.copy()
        changed[2] = 4
        self.assertEqual(
            highlighting.token_edits(old, changed, False),
            [{"start": 2, "deleteCount": 1, "data": [4]}],
        )
        changed[-3] = 7
        sparse = highlighting.token_edits(old, changed, True)
        single = highlighting.token_edits(old, changed, False)
        self.assertEqual(len(sparse), 2)
        self.assertLess(len(compact(sparse)), len(compact(single)))
        self.assertEqual(replay(old, sparse), changed)
        for count in (64, 65):
            many = old.copy()
            for i in range(count):
                many[i * 35 + 2] += 1
            edits = highlighting.token_edits(old, many, True)
            self.assertEqual(len(edits), 64 if count == 64 else 1)
            self.assertEqual(replay(old, edits), many)

        rng = Random(23)
        for _ in range(250):
            data = old.copy()
            for _ in range(6):
                i = rng.randrange(0, len(data), 5)
                data[i : i + rng.choice((0, 5, 10))] = [0, 2, rng.randrange(1, 8), 0, 1]
            single = highlighting.token_edits(old, data, False)
            sparse = highlighting.token_edits(old, data, True)
            self.assertLessEqual(len(single), 1)
            self.assertLessEqual(len(compact(sparse)), len(compact(single)))
            for edits in (single, sparse):
                self.assertEqual(replay(old, edits), data)

    def test_sparse_negotiation_requires_boolean(self):
        from session import Server

        for value in (0, 1, None, "true", []):
            with self.assertRaises(ValueError):
                Server(None).initialize(
                    {"initializationOptions": {"semapraxSparseTokenEdits": value}}
                )

    def test_tokens_full_range_and_modifiers(self):
        doc = document()
        full = request(doc, "full")
        kind = highlighting.LEGEND["tokenTypes"].index("function")
        self.assertEqual(full["data"], [1, 3, 5, kind, 1, 0, 10, 5, kind, 0])
        index = Index(SOURCE)
        start = SOURCE.index(b"score")
        partial = request(doc, "range", {"range": index.range(start, start + 5)})
        self.assertEqual(partial["data"], [1, 3, 5, kind, 1])
        self.assertEqual(doc.tokens, full)

    def test_utf8_and_utf16_and_delta(self):
        source = "// 😀\nfn score() { score() }\n".encode()
        old = document(source)
        first = request(old, "full", encoding="utf-8")
        self.assertEqual(
            request(
                old, "full/delta", {"previousResultId": first["resultId"]}, "utf-8"
            )["edits"],
            [],
        )
        changed = document(b"// new\n" + source, epoch=2, version=2)
        changed.previous_tokens = first
        delta = request(
            changed, "full/delta", {"previousResultId": first["resultId"]}, "utf-8"
        )
        new = request(changed, "full", encoding="utf-8")
        self.assertEqual(replay(first["data"], delta["edits"]), new["data"])
        self.assertNotEqual(first["resultId"], new["resultId"])
        self.assertEqual(
            request(changed, "full/delta", {"previousResultId": "unknown"}, "utf-8"),
            new,
        )
        reopened = document(source, epoch=3, version=1)
        self.assertNotEqual(
            request(reopened, "full", encoding="utf-8")["resultId"], first["resultId"]
        )
        self.assertNotEqual(
            request(reopened, "full", encoding="utf-16")["resultId"], first["resultId"]
        )

    def test_unicode_token_lengths(self):
        source = "fn naïve() {}\n".encode()
        a, b = 3, 3 + len("naïve".encode())
        row = {
            "id": "probe.unicode",
            "name": "naïve",
            "kind": "function",
            "start": 0,
            "end": len(source) - 1,
            "name_start": a,
            "name_end": b,
            "children": [],
        }
        doc = SimpleNamespace(
            source=source,
            epoch=1,
            version=1,
            outline=[row],
            sites=None,
            tokens=None,
            previous_tokens=None,
        )
        self.assertEqual(request(doc, "full", encoding="utf-16")["data"][2], 5)
        self.assertEqual(request(doc, "full", encoding="utf-8")["data"][2], 6)

    def test_utf32_scalar_offsets_and_token_delta(self):
        source = "😀 fn score() { score() }\n".encode()
        first_doc = document(source)
        first = request(first_doc, "full", encoding="utf-32")
        self.assertEqual(first["data"][1], 5)
        self.assertEqual(
            request(document(source), "full", encoding="utf-16")["data"][1], 6
        )
        edited = document("😀😀 fn score() { score() }\n".encode(), epoch=2, version=2)
        edited.previous_tokens = first
        delta = request(
            edited, "full/delta", {"previousResultId": first["resultId"]}, "utf-32"
        )
        full = request(edited, "full", encoding="utf-32")
        self.assertEqual(replay(first["data"], delta["edits"]), full["data"])
        self.assertEqual(full["data"][1], 6)

    def test_declaration_only_and_call_only_inventory(self):
        doc = document()
        doc.sites = None
        self.assertEqual(len(request(doc, "full")["data"]), 5)
        doc = document()
        doc.outline = None
        self.assertEqual(len(request(doc, "full")["data"]), 10)
        doc.sites = None
        self.assertEqual(request(doc, "full")["data"], [])

    def test_invalid_requests_and_spans(self):
        doc = document()
        with self.assertRaises(ValueError):
            request(doc, "full/delta", {"previousResultId": True})
        self.assertIsNone(doc.tokens)
        with self.assertRaises(ValueError):
            request(
                doc,
                "range",
                {
                    "range": {
                        "start": {"line": 1, "character": 9},
                        "end": {"line": 1, "character": 0},
                    }
                },
            )
        bad = document()
        bad.sites["calls"][0]["start"] += 1
        with self.assertRaises(ValueError):
            request(bad, "full")
        bad = document()
        bad.outline = copy.deepcopy(bad.outline)
        bad.outline[0]["name_end"] += 1
        with self.assertRaises(ValueError):
            request(bad, "full")


if __name__ == "__main__":
    unittest.main()
