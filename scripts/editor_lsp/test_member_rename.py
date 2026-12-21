"""Live LSP member and case rename through checked semantic transactions."""

import os
from pathlib import Path
import tempfile
import unittest

from positions import Index
from test_live import Client

SOURCE = b"""module patch.member;
@id("patch.box") record Box { @id("patch.box.value") value: i64, @id("patch.box.other") other: i64, }
@id("patch.other") record Other { @id("patch.other.value") value: i64, }
@id("patch.outcome") variant Outcome {
 @id("patch.outcome.ok") Ok { @id("patch.outcome.ok.value") value: i64, @id("patch.outcome.ok.other") other: i64, },
 @id("patch.outcome.err") Err,
}
@id("patch.extract") fn extract(input: Box)->i64{match input {Box { value, other }=>value+other,}}
@id("patch.unwrap") fn unwrap(input: Outcome)->i64{match input {Outcome::Ok { value, other }=>value+other,Outcome::Err {}=>0,}}
@id("app.main") fn main()->i64{extract(Box { value: 38, other: 1 })+unwrap(Outcome::Ok { value: 2, other: 1 })+Other { value: 0 }.value}
"""


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class MemberRenameTests(unittest.TestCase):
    def test_member_case_uses_and_versions(self):
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as temp:
            scratch = Path(temp) / "scratch"
            scratch.mkdir()
            uri = (Path(temp) / "unsaved.spx").as_uri()
            for encoding in ("utf-8", "utf-16"):
                with self.subTest(encoding=encoding):
                    client = Client(Path(os.environ["SPX"]).resolve(), scratch)
                    try:
                        client.send(
                            "initialize",
                            {
                                "capabilities": {
                                    "general": {"positionEncodings": [encoding]},
                                    "workspace": {
                                        "workspaceEdit": {"documentChanges": True}
                                    },
                                    "textDocument": {
                                        "rename": {"prepareSupport": True}
                                    },
                                }
                            },
                            1,
                        )
                        self.assertIn("result", client.receive())
                        client.send("initialized", {})
                        client.send(
                            "textDocument/didOpen",
                            {
                                "textDocument": {
                                    "uri": uri,
                                    "version": 4,
                                    "text": SOURCE.decode(),
                                }
                            },
                        )
                        self.assertEqual(client.receive()["params"]["version"], 4)
                        index = Index(SOURCE, encoding)
                        serial = 1

                        def request(method, offset, new=None, version=4):
                            nonlocal serial
                            serial += 1
                            params = {
                                "textDocument": {"uri": uri, "version": version},
                                "position": index.position(offset),
                            }
                            if new is not None:
                                params["newName"] = new
                            client.send(method, params, serial)
                            response = client.receive()
                            self.assertEqual(response["id"], serial)
                            self.assertNotIn("error", response)
                            return response["result"]

                        def rename(offset, new):
                            change = request("textDocument/rename", offset, new)
                            self.assertIsNotNone(change)
                            self.assertEqual(len(change["documentChanges"]), 1)
                            change = change["documentChanges"][0]
                            self.assertEqual(
                                change["textDocument"], {"uri": uri, "version": 4}
                            )
                            result = SOURCE
                            for edit in reversed(change["edits"]):
                                start = index.offset(edit["range"]["start"])
                                end = index.offset(edit["range"]["end"])
                                result = (
                                    result[:start]
                                    + edit["newText"].encode()
                                    + result[end:]
                                )
                            return result

                        record_decl = SOURCE.index(b"value: i64")
                        record_use = SOURCE.index(b"Box { value, other }") + len(
                            b"Box { "
                        )
                        case_decl = SOURCE.index(b"Ok {")
                        case_use = SOURCE.index(b"Outcome::Ok") + len(b"Outcome::")
                        payload_decl = SOURCE.index(
                            b"value: i64", SOURCE.index(b"variant Outcome")
                        )
                        payload_use = SOURCE.index(
                            b"Outcome::Ok { value, other }"
                        ) + len(b"Outcome::Ok { ")
                        for declaration, use, old, new in (
                            (record_decl, record_use, "value", "payload"),
                            (case_decl, case_use, "Ok", "Success"),
                            (payload_decl, payload_use, "value", "payload"),
                        ):
                            for offset in (declaration, use):
                                self.assertEqual(
                                    request("textDocument/prepareRename", offset)[
                                        "placeholder"
                                    ],
                                    old,
                                )
                            self.assertEqual(rename(declaration, new), rename(use, new))
                        record = rename(record_use, "payload")
                        self.assertIn(b"payload: value", record)
                        self.assertIn(b"Other { value: 0 }.value", record)
                        self.assertIn(b"Outcome::Ok { value:", record)
                        payload = rename(payload_use, "payload")
                        self.assertIn(b"payload: value", payload)
                        self.assertIn(b"Box { value:", payload)
                        self.assertIn(b"Other { value: 0 }.value", payload)
                        case = rename(case_use, "Success")
                        self.assertIn(b"Outcome::Success", case)
                        self.assertIn(b"Outcome::Err", case)
                        self.assertIsNone(
                            request("textDocument/rename", record_decl, "other")
                        )
                        self.assertIsNone(
                            request("textDocument/rename", payload_decl, "other")
                        )
                        self.assertIsNone(
                            request("textDocument/rename", case_decl, "Err")
                        )
                        self.assertIsNone(
                            request("textDocument/rename", record_use, "payload", 3)
                        )
                        self.assertIsNone(
                            request("textDocument/prepareRename", record_use, version=3)
                        )
                        client.send(
                            "textDocument/didChange",
                            {
                                "textDocument": {"uri": uri, "version": 5},
                                "contentChanges": [{"text": SOURCE.decode()}],
                            },
                        )
                        self.assertEqual(client.receive()["params"]["version"], 5)
                        self.assertIsNone(
                            request("textDocument/rename", record_use, "payload", 4)
                        )
                        updated = request(
                            "textDocument/rename", record_use, "payload", 5
                        )
                        self.assertEqual(
                            updated["documentChanges"][0]["textDocument"]["version"], 5
                        )
                    finally:
                        client.close()


if __name__ == "__main__":
    unittest.main()
