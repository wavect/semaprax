"""Validation and per-document reuse of compiler-supplied argument examples."""

from copy import deepcopy
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import completion
from positions import Index
from projection import digest
from session import Document
from wire import compact

SOURCE = "// 🧭\r\nchoose(First::Re".encode()
POS = len(SOURCE)
SIGNATURE = "textDocument/signatureHelp"
COMPLETION = "textDocument/completion"


def option(text, case):
    return {
        "text": text,
        "case": case,
        "variant": "choice",
        "candidate_sha256": digest(SOURCE + text.encode()),
    }


def evidence():
    return {
        "schema": "semaprax.editor-buffer.v1",
        "operation": "complete",
        "source_sha256": digest(SOURCE),
        "projection": {
            "schema": "semaprax.complete.v1",
            "owner": "main",
            "target": "pick",
            "name": "choose",
            "parameters": [
                {"name": "value", "type": "First", "mode": "value"},
                {"name": "enabled", "type": "bool", "mode": "value"},
            ],
            "result": "i64",
            "active": 0,
            "missing": 2,
            "call_start": SOURCE.index(b"choose"),
            "start": POS,
            "end": POS,
            "options": [
                option("ady {}, false)", "choice.ready"),
                option("try {}, false)", "choice.retry"),
            ],
        },
    }


class CompletionTests(unittest.TestCase):
    def setUp(self):
        path = Path(__file__).resolve()
        self.worker = SimpleNamespace(compiler=path, scratch=path.parent)
        self.doc = Document(SOURCE, 7, None, 3)
        self.position = Index(SOURCE).position(POS)
        mock = patch.object(completion._resident, "invoke")
        self.addCleanup(mock.stop)
        self.invoke = mock.start()
        self.invoke.return_value = (0, compact(evidence()) + b"\n")

    def get(self, method=COMPLETION, position=None):
        return completion.answer(
            self.worker,
            self.doc,
            "utf-16",
            method,
            {"position": self.position if position is None else position},
        )

    def test_share_only_exact_source_epoch_version_and_offset(self):
        signature = self.get(SIGNATURE)
        self.assertEqual(signature["activeParameter"], 0)
        self.assertEqual(
            signature["signatures"][0]["label"],
            "choose(value: First, enabled: bool) -> i64",
        )
        edits = self.get()
        self.assertEqual(
            [x["label"] for x in edits], ["First::Ready {}", "First::Retry {}"]
        )
        self.assertEqual(
            [x["textEdit"]["newText"] for x in edits],
            ["ady {}, false)", "try {}, false)"],
        )
        self.assertEqual(
            edits[0]["textEdit"]["range"],
            {"start": self.position, "end": self.position},
        )
        self.assertEqual(self.invoke.call_count, 1)
        self.assertEqual(
            self.invoke.call_args.args[0][1:],
            ["editor-buffer", "complete", str(POS), "65536"],
        )
        self.assertEqual(self.invoke.call_args.args[1], SOURCE)
        edits[0]["textEdit"]["newText"] = "tampered"
        self.assertEqual(self.get()[0]["textEdit"]["newText"], "ady {}, false)")
        self.doc.version += 1
        self.assertEqual(len(self.get()), 2)
        self.doc.epoch += 1
        self.assertEqual(len(self.get()), 2)
        self.assertEqual(self.invoke.call_count, 3)
        self.assertIsNone(self.get(SIGNATURE, Index(SOURCE).position(POS - 1)))
        self.assertIsNone(self.doc.completion)
        self.assertEqual(len(self.get()), 2)
        self.doc.source = SOURCE.replace(b"First", b"Third")
        self.assertEqual(self.get(), [])
        self.assertEqual(self.invoke.call_count, 6)

    def test_blocked_and_invalid_positions_do_not_spawn(self):
        for bad in [
            {"line": 0, "character": 4},
            {"line": True, "character": 2},
            {"line": 99, "character": 0},
        ]:
            self.assertEqual(self.get(COMPLETION, bad), [])
            self.assertIsNone(self.get(SIGNATURE, bad))
        self.invoke.assert_not_called()
        self.get()
        self.assertIsNotNone(self.doc.completion)
        self.doc.block()
        self.assertIsNone(self.doc.completion)
        self.assertIsNone(self.get(SIGNATURE))
        self.assertEqual(self.get(), [])
        self.assertEqual(self.invoke.call_count, 1)

    def reject(self, raw, rc=0):
        self.invoke.return_value = (rc, raw)
        self.assertEqual(self.get(), [])
        self.assertIsNone(self.get(SIGNATURE))
        self.assertIsNone(self.doc.completion)

    def test_whole_report_rejection_for_malformed_envelopes(self):
        valid = compact(evidence()) + b"\n"
        self.reject(valid, 1)
        for raw in [
            valid[:-1],
            valid + b"\n",
            valid + valid,
            b"\xff\n",
            b" " * 65536 + valid,
            b'{"schema":"bad",' + valid[1:],
            b"[]\n",
        ]:
            self.reject(raw)
        for field in (
            "schema",
            "operation",
            "source_sha256",
            "projection",
            "unexpected",
        ):
            doc = evidence()
            doc[field] = "unknown"
            self.reject(compact(doc) + b"\n")
        self.invoke.side_effect = OSError("timeout")
        self.assertEqual(self.get(), [])

    def test_wrong_slots_types_receiver_metadata_and_late_bad_edit_withhold_all_answers(
        self,
    ):
        for patch_fields in [
            {"schema": "v2"},
            {"target": ""},
            {"name": "other"},
            {"owner": "\n"},
            {"start": POS - 1},
            {"end": POS + 1},
            {"call_start": 4},
            {"call_start": False},
            {"active": False},
            {"active": -1},
            {"missing": 3},
            {"missing": 0},
            {"receiver": "a"},
            {"dispatch": "dynamic", "receiver": "a", "declaring_class": "b"},
            {"dispatch": "super", "receiver": "a", "declaring_class": "a"},
            {"options": []},
            {"options": evidence()["projection"]["options"] * 7},
            {"command": {}},
        ]:
            with self.subTest(patch=patch_fields):
                doc = evidence()
                doc["projection"].update(patch_fields)
                self.reject(compact(doc) + b"\n")
        for field, value in [
            ("mode", "borrow"),
            ("name", "enabled"),
            ("type", "Second"),
        ]:
            doc = evidence()
            doc["projection"]["parameters"][0][field] = value
            self.reject(compact(doc) + b"\n")
        baseline = evidence()["projection"]["options"]
        for bad in [
            {"candidate_sha256": digest(SOURCE)},
            {"case": None},
            {"case": "choice.ready"},
            {"variant": "other"},
            {"additionalTextEdits": []},
            deepcopy(baseline[0]),
            option("try {}, true)", "bad"),
            option("try {}, false)))))", "bad"),
            option("try {}, false); action()", "bad"),
            option("try {\n}, false)", "bad"),
        ]:
            doc = evidence()
            doc["projection"]["options"][1].update(bad)
            self.reject(compact(doc) + b"\n")
