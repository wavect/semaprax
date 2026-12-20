"""Checked action binding tests, plus an opt-in real compiler control."""

import copy
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import actions
import projection

SOURCE = b'module sample;\n@id("main") fn main() -> i64 { 1i64 }\n'
URI = "file:///document.spx"
START = SOURCE.index(b"1i64")
ROW = {
    "code": "SPX-P003",
    "severity": "error",
    "message": "bad suffix",
    "path": "probe.spx",
    "location": {"line": 2, "column": 33, "start": START, "end": START + 1},
    "help": None,
}


def publication():
    return projection.publish(URI, 7, SOURCE, [ROW], "utf-16")


def parameters(pub):
    diag = pub["params"]["diagnostics"][0]
    return {
        "textDocument": {"uri": URI},
        "range": diag["range"],
        "context": {"diagnostics": [copy.deepcopy(diag)]},
    }


def report():
    candidate = SOURCE[: START + 1] + SOURCE[START + 4 :]
    return {
        "schema": "semaprax.editor-buffer.v1",
        "operation": "suggest",
        "source_sha256": projection.digest(SOURCE),
        "projection": {
            "status": "rejected",
            "outcome": "checked",
            "candidate_sha256": projection.digest(candidate),
            "candidate_warnings": 0,
            "rounds": 1,
            "edits": [[START + 1, START + 4, "", "SPX-P003"]],
        },
    }


class ActionTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.compiler = self.root / "compiler"
        self.compiler.write_text("fixture")
        self.pub = publication()
        self.params = parameters(self.pub)

    def tearDown(self):
        self.temp.cleanup()

    def run_offer(self, doc=None):
        output = json.dumps(report() if doc is None else doc).encode() + b"\n"
        with patch.object(actions._resident, "invoke", return_value=(0, output)):
            return actions.offer(
                self.compiler, self.root, SOURCE, "utf-16", self.pub, self.params
            )

    def test_adjacent_edit_and_version_binding(self):
        result = self.run_offer()
        self.assertEqual(len(result), 1)
        change = result[0]["edit"]["documentChanges"][0]
        self.assertEqual(change["textDocument"], {"uri": URI, "version": 7})
        self.assertEqual(change["edits"][0]["newText"], "")

    def test_stale_mismatch_filter_and_range_refuse(self):
        self.params["context"]["diagnostics"][0]["data"]["version"] = 6
        self.assertEqual(self.run_offer(), [])
        self.params = parameters(self.pub)
        self.params["context"]["only"] = ["source.fixAll"]
        self.assertEqual(self.run_offer(), [])
        self.params = parameters(self.pub)
        self.params["range"] = {
            "start": {"line": 0, "character": 0},
            "end": {"line": 0, "character": 1},
        }
        self.assertEqual(self.run_offer(), [])
        self.params = parameters(self.pub)
        self.params["textDocument"]["uri"] = "file:///other"
        self.assertEqual(self.run_offer(), [])

    def test_rejects_bad_digests_codes_and_overlapping_edits(self):
        for mutate in ("source", "candidate", "code", "overlap"):
            doc = report()
            if mutate == "source":
                doc["source_sha256"] = "wrong"
            if mutate == "candidate":
                doc["projection"]["candidate_sha256"] = "wrong"
            if mutate == "code":
                doc["projection"]["edits"][0][3] = "SPX-T215"
            if mutate == "overlap":
                doc["projection"]["edits"].append(
                    [START + 2, START + 3, "", "SPX-P003"]
                )
            self.assertEqual(self.run_offer(doc), [])

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_live_suggestion(self):
        result = actions.offer(
            Path(os.environ["SPX"]), self.root, SOURCE, "utf-16", self.pub, self.params
        )
        self.assertEqual(len(result), 1)
        self.assertEqual(
            result[0]["edit"]["documentChanges"][0]["edits"][0]["newText"], ""
        )


if __name__ == "__main__":
    unittest.main()
