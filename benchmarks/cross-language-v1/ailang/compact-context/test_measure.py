"""Independent exact reconstruction and mutation controls."""

import importlib.util
import json
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "compact_measure", Path(__file__).with_name("measure.py")
)
measure = importlib.util.module_from_spec(spec)
spec.loader.exec_module(measure)


class WireControls(unittest.TestCase):
    def setUp(self):
        self.original = b"module x;\n"
        self.candidate = b"module x;"
        self.doc = {
            "schema": "semaprax.editor-buffer.v1",
            "operation": "compact-source-reversible",
            "source_sha256": measure.sha(self.original),
            "projection": {
                "status": "valid",
                "source": self.candidate.decode(),
                "candidate_sha256": measure.sha(self.candidate),
                "reverse_edits": [[9, 9, "\n"]],
            },
        }

    def validate(self, doc):
        return measure.validate(
            json.dumps(doc).encode(), "compact-source-reversible", self.original
        )

    def test_exact_restore_and_mutations(self):
        self.assertEqual(self.validate(self.doc), self.candidate)
        for mutate in (
            lambda d: d["projection"].update(reverse_edits=[]),
            lambda d: d["projection"].update(reverse_edits=[[9, 9, "x"]]),
            lambda d: d["projection"].update(reverse_edits=[[10, 10, "\n"]]),
            lambda d: d["projection"].update(reverse_edits=[[9, 9, "\n"], [0, 0, " "]]),
            lambda d: d.update(source_sha256=measure.sha(b"stale")),
            lambda d: d["projection"].update(source="module y;"),
        ):
            doc = json.loads(json.dumps(self.doc))
            mutate(doc)
            with self.assertRaises((ValueError, KeyError, TypeError)):
                self.validate(doc)

    def test_empty_and_unicode_whitespace(self):
        self.assertEqual(
            measure.restore(b"ab", [[1, 1, "\u2003"]]), "a\u2003b".encode()
        )
        self.assertEqual(measure.restore(b"a b", [[1, 2, ""]]), b"ab")
        with self.assertRaises(ValueError):
            measure.restore(b"ab", [[1, 1, "x"]])


if __name__ == "__main__":
    unittest.main()
