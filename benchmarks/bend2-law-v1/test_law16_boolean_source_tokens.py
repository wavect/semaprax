"""Focused offline controls. Requires both verified local vocabulary files."""
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import law16_boolean_source_tokens as study


class BooleanSourceTokens(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.saved = study.render()

    def test_scopes_and_provider_only_replacement(self):
        doc = json.loads(self.saved)
        self.assertEqual(set(doc["accepted"]), {
            "negation/candidate", "refactor/candidate", "edit/before", "edit/after",
        })
        self.assertEqual(set(doc["rejected_controls"]), {"negation", "refactor", "edit"})
        for task, row in [*doc["accepted"].items(), *doc["rejected_controls"].items()]:
            project = task.split("/")[0] == "edit"
            for lane, size in (("semaprax", 5 if project else 4), ("bend", 3 if project else 1)):
                files = row[lane]["files"]
                self.assertEqual(len(files), size)
                for key in ("bytes", "cl100k_base", "o200k_base"):
                    self.assertEqual(sum(f[key] for f in files), row[lane]["total"][key])
        for lane, provider in (("bend", "core.bend"), ("semaprax", "core/core.spx")):
            after = doc["accepted"]["edit/after"][lane]["files"]
            replacement = doc["edit_after_changed_files_only"][lane]
            self.assertEqual(replacement["files"], [r for r in after if r["path"].endswith("/" + provider)])
            self.assertEqual(len(replacement["files"]), 1)

    def test_stale_support_even_when_both_copies_change(self):
        original = study.read

        def alter(path):
            data = original(path)
            if path.parts[-2:] == ("semaprax-candidate", "semaprax.toml"):
                return data + b"\n"
            return data

        with patch.object(study, "read", alter):
            with self.assertRaisesRegex(ValueError, "refactor support drift"):
                study.authenticated_inputs()

    def test_scope_and_receipt_omissions(self):
        directory = study.FIX / "law16-boolean-project-edit-v1/semaprax-before"
        with self.assertRaisesRegex(ValueError, "scope"):
            study.tree(directory, study.EDIT_FILES["semaprax"] - {"tests/tests.spx"})
        for field in ("accepted", "rejected_controls", "edit_after_changed_files_only"):
            doc = json.loads(self.saved)
            del doc[field]
            with self.assertRaisesRegex(ValueError, "full recount"):
                study.verify((json.dumps(doc, indent=2, sort_keys=True) + "\n").encode(), self.saved)
        before = {"core": b"old", "runner": b"main"}
        for bad in (before, {"core": b"new"}, {"core": b"new", "runner": b"changed"}):
            with self.assertRaises(ValueError):
                study.changed(before, bad, "core")


if __name__ == "__main__":
    unittest.main()
