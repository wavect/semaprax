import copy
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))
import formatting
from positions import Index
from projection import digest


def receipt(source, edits, canonical, mode="range"):
    return {
        "schema": "semaprax.editor-buffer.v1",
        "operation": "format-edits",
        "source_sha256": digest(source),
        "projection": {
            "schema": "semaprax.fmt-edits.v1",
            "checked": 1,
            "canonical": False,
            "max_replacement_bytes": 4096,
            "max_edits": 64,
            "changes": [
                {
                    "path": "editor.spx",
                    "line": 1,
                    "source_sha256": digest(source),
                    "canonical_sha256": digest(canonical),
                    "mode": mode,
                    "replacement_bytes": sum(len(e[2].encode()) for e in edits),
                    "edits": edits,
                }
            ],
        },
    }


def apply(source, edits, encoding):
    index = Index(source, encoding)
    converted = [
        (
            index.offset(e["range"]["start"]),
            index.offset(e["range"]["end"]),
            e["newText"].encode(),
        )
        for e in edits
    ]
    for start, end, text in reversed(converted):
        source = source[:start] + text + source[end:]
    return source


class FormattingTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR"))
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.compiler = self.root / "compiler"
        self.compiler.write_text("fixture")

    def answer(self, source, doc, encoding="utf-16"):
        raw = (
            json.dumps(doc, ensure_ascii=False, separators=(",", ":")).encode() + b"\n"
        )
        with patch.object(
            formatting.actions._resident, "invoke", return_value=(0, raw)
        ):
            return formatting.answer(self.compiler, self.root, source, encoding)

    def test_receipt_and_crlf_boundary(self):
        source = "😀\r\n".encode()
        for encoding in ("utf-16", "utf-8"):
            doc = receipt(source, [[4, 5, ""]], "😀\n".encode())
            edits = self.answer(source, doc, encoding)
            self.assertEqual(len(edits), 1)
            self.assertEqual(apply(source, edits, encoding), "😀\n".encode())
        source = "😀x".encode()
        edits = self.answer(source, receipt(source, [[4, 5, "y"]], "😀y".encode()))
        self.assertEqual(apply(source, edits, "utf-16"), "😀y".encode())

    def test_hostile_receipts(self):
        source = b"abcdef"
        original = receipt(source, [[1, 2, "X"]], b"aXcdef")
        mutations = [
            lambda d: d.__setitem__("source_sha256", "wrong"),
            lambda d: d.__setitem__("operation", "other"),
            lambda d: d["projection"].__setitem__("checked", True),
            lambda d: d["projection"]["changes"][0].__setitem__(
                "canonical_sha256", "wrong"
            ),
            lambda d: d["projection"]["changes"][0].__setitem__(
                "source_sha256", "wrong"
            ),
            lambda d: d["projection"]["changes"][0].__setitem__("path", "other"),
            lambda d: d["projection"]["changes"][0].__setitem__(
                "replacement_bytes", True
            ),
            lambda d: d["projection"]["changes"][0].__setitem__(
                "edits", [[True, 2, "X"]]
            ),
            lambda d: d["projection"]["changes"][0].__setitem__("edits", [[2, 1, "X"]]),
            lambda d: d["projection"]["changes"][0].__setitem__(
                "edits", [[1, 3, "X"], [2, 4, "Y"]]
            ),
            lambda d: d["projection"]["changes"][0].__setitem__(
                "omitted", "edit_budget_exceeded"
            ),
        ]
        for number, mutate in enumerate(mutations):
            doc = copy.deepcopy(original)
            mutate(doc)
            with self.subTest(case=number):
                self.assertEqual(self.answer(source, doc), [])
        doc = receipt("😀".encode(), [[1, 2, "x"]], b"x")
        self.assertEqual(self.answer("😀".encode(), doc), [])
        with patch.object(
            formatting.actions._resident, "invoke", return_value=(1, b"")
        ):
            self.assertEqual(
                formatting.answer(self.compiler, self.root, source, "utf-16"), []
            )

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_live_unicode_comments_crlf_and_canonical(self):
        compiler = Path(os.environ["SPX"]).resolve()
        source = 'module demo;\r\n// 😀 café\r\n@id("demo.main")\r\nfn main() -> i64 { 42 }\r\n'.encode()
        for encoding in ("utf-16", "utf-8"):
            edits = formatting.answer(compiler, self.root, source, encoding)
            self.assertTrue(edits)
            canonical = apply(source, edits, encoding)
            self.assertIn("// 😀 café".encode(), canonical)
            self.assertEqual(
                formatting.answer(compiler, self.root, canonical, encoding), []
            )
        self.assertEqual(
            formatting.answer(compiler, self.root, b"module ?", "utf-16"), []
        )


if __name__ == "__main__":
    unittest.main()
