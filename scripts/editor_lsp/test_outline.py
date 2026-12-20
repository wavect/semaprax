import copy
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))
import outline
from actions import _resident
from positions import Index
from projection import digest

SOURCE = b"record Account {\n  id: i64,\n}\nfn main() {}\n"
URI = "file:///unsaved.spx"


def row(ident, name, kind, start, end, children=None):
    a = SOURCE.index(name.encode(), start, end)
    return {
        "id": ident,
        "name": name,
        "kind": kind,
        "start": start,
        "end": end,
        "name_start": a,
        "name_end": a + len(name.encode()),
        "children": children or [],
    }


def envelope():
    field = row("field.id", "id", "field", SOURCE.index(b"id:"), SOURCE.index(b",") + 1)
    record = row(
        "record.account", "Account", "record", 0, SOURCE.index(b"}") + 1, [field]
    )
    function = row(
        "function.main", "main", "function", SOURCE.index(b"fn "), len(SOURCE) - 1
    )
    return {
        "schema": "semaprax.editor-buffer.v1",
        "operation": "outline",
        "source_sha256": digest(SOURCE),
        "projection": {
            "schema": "semaprax.outline.v1",
            "declarations": [record, function],
        },
    }


class OutlineTests(unittest.TestCase):
    def setUp(self):
        self.rows = outline.validate(SOURCE, envelope())
        self.index = Index(SOURCE)
        self.params = {"textDocument": {"uri": URI}}

    def answer(self, method, params=None, hierarchical=True, fold_limit=100):
        return outline.answer(
            self.rows,
            SOURCE,
            "utf-16",
            URI,
            "textDocument/" + method,
            params or self.params,
            hierarchical=hierarchical,
            fold_limit=fold_limit,
        )

    def test_symbols_hover_definition_and_selection(self):
        nested = self.answer("documentSymbol")
        self.assertEqual(nested[0]["detail"], "record.account")
        self.assertEqual(nested[0]["children"][0]["detail"], "field.id")
        flat = self.answer("documentSymbol", hierarchical=False)
        self.assertEqual(flat[1]["containerName"], "Account")
        point = self.index.position(SOURCE.index(b"id:"))
        params = {**self.params, "position": point}
        self.assertIn(
            "Owner: Account", self.answer("hover", params)["contents"]["value"]
        )
        self.assertEqual(
            self.answer("definition", params)["range"],
            nested[0]["children"][0]["selectionRange"],
        )
        select = self.answer(
            "selectionRange",
            {**self.params, "positions": [point, self.index.position(len(SOURCE))]},
        )
        self.assertEqual(select[0]["range"], nested[0]["children"][0]["selectionRange"])
        self.assertEqual(select[0]["parent"]["parent"]["range"], nested[0]["range"])
        self.assertEqual(select[1]["range"]["start"], select[1]["range"]["end"])
        self.assertEqual(
            self.answer("foldingRange", fold_limit=1), [{"startLine": 0, "endLine": 2}]
        )
        self.assertEqual(self.answer("foldingRange", fold_limit=0), [])

    def test_invalid_envelopes(self):
        mutations = [
            lambda e: e.__setitem__("source_sha256", "wrong"),
            lambda e: e["projection"].__setitem__("schema", "wrong"),
            lambda e: e["projection"]["declarations"][0].__setitem__("name", "Other"),
            lambda e: e["projection"]["declarations"][0].__setitem__(
                "name_start", True
            ),
            lambda e: e["projection"]["declarations"][0]["children"][0].__setitem__(
                "id", "record.account"
            ),
            lambda e: e["projection"]["declarations"][0]["children"][0].__setitem__(
                "kind", "case"
            ),
            lambda e: e["projection"]["declarations"][0]["children"][0].__setitem__(
                "end", len(SOURCE)
            ),
            lambda e: e["projection"]["declarations"][1].__setitem__("start", 1),
            lambda e: e["projection"]["declarations"][0].__setitem__("extra", 1),
            lambda e: e["projection"]["declarations"][0].__setitem__("id", ""),
        ]
        for number, mutate in enumerate(mutations):
            doc = copy.deepcopy(envelope())
            mutate(doc)
            with self.subTest(case=number), self.assertRaises(ValueError):
                outline.validate(SOURCE, doc)
        with self.assertRaises(ValueError):
            outline.validate(b"\xff", envelope())

    def test_load_and_refusal(self):
        with tempfile.TemporaryDirectory() as temp:
            scratch = Path(temp)
            compiler = scratch / "compiler"
            compiler.write_text("fixture")
            raw = json.dumps(envelope(), separators=(",", ":")).encode() + b"\n"
            with patch.object(_resident, "invoke", return_value=(0, raw)) as invoke:
                self.assertEqual(outline.load(compiler, scratch, SOURCE), self.rows)
                self.assertEqual(
                    invoke.call_args.args[0],
                    [str(compiler), "editor-buffer", "outline"],
                )
            with patch.object(_resident, "invoke", return_value=(1, b"")):
                with self.assertRaises(ValueError):
                    outline.load(compiler, scratch, SOURCE)


if __name__ == "__main__":
    unittest.main()
