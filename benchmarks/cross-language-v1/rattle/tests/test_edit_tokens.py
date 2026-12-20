"""Offline structure and corruption controls. The CLI recount uses the real tokenizer."""

from copy import deepcopy
import json
from pathlib import Path
import unittest

from . import _support  # noqa: F401
from rattle.common import EvidenceError, parse
from rattle.edit_tokens import apply_edit, one_edit, recount, summarize


class ByteCounter:
    def count(self, data, name):
        assert name == "o200k_base"
        return len(data)


def archive():
    record = parse((Path(__file__).resolve().parents[1] / "local-edit-tokens.json").read_bytes())
    for case in record["cases"]:
        for row in case["events"]:
            for key in ("full_request", "edit_request", "response"):
                row[key]["o200k_base"] = row[key]["bytes"]
    return record


class EditTokens(unittest.TestCase):
    def test_utf8_offsets_and_reconstruction(self):
        patch = one_edit("a", "π + 1", "π + 20")
        self.assertEqual(patch, {"path": "a", "start": 5, "end": 6, "text": "20"})
        self.assertEqual(apply_edit("π + 1", patch), "π + 20")
        for invalid in [
            dict(patch, start=1),
            dict(patch, start=True),
            dict(patch, end=999),
            dict(patch, other=0),
        ]:
            with self.subTest(invalid=invalid), self.assertRaises((ValueError, EvidenceError)):
                apply_edit("π + 1", invalid)
        for old, new in [("🍁", "🍂"), ("xπ", "x"), ("", "π"), ("left + right", "right + left")]:
            self.assertEqual(apply_edit(old, one_edit("a", old, new)), new)

    def test_recount_and_corruption(self):
        result = archive()
        self.assertTrue(recount(result, ByteCounter()))
        changes = []
        for section in ("full_request", "edit_request", "response"):
            bad = deepcopy(result)
            bad["cases"][0]["events"][0][section]["o200k_base"] += 1
            changes.append(bad)
        bad = deepcopy(result)
        bad["cases"][1]["events"].reverse()
        changes.append(bad)
        bad = deepcopy(result)
        bad["cases"][0]["sources"]["app.spx"] += "x"
        changes.append(bad)
        for bad in changes:
            with self.assertRaises(EvidenceError):
                recount(bad, ByteCounter())

    def test_rehashed_frames_still_have_to_replay(self):
        for index, key, change in (
            (0, "edit_request", lambda r: r["params"]["edits"][0].update(start=0)),
            (1, "response", lambda r: r["result"].update(authority=True)),
            (2, "response", lambda r: r["error"]["data"]["diagnostics"][0].update(code="SPX-P201")),
            (3, "response", lambda r: r["result"]["payload"].update(generation_reused=True)),
        ):
            data = archive()
            row = data["cases"][1]["events"][index]
            payload = json.loads(row[key]["frame"])
            change(payload)
            row[key] = summarize((json.dumps(payload) + "\n").encode(), ByteCounter())
            with self.subTest(index=index), self.assertRaises(EvidenceError):
                recount(data, ByteCounter())
