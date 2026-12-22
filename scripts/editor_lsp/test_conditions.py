"""Opt-in live checks of condition limits, diagnostics and editor recovery."""

import os
from pathlib import Path
import tempfile
import unittest

from test_live import Client
from positions import Index
from projection import digest


def module(condition):
    return (
        'module lazy;\n@id("app.main") fn main() -> i64 { if '
        + condition
        + " { 42 } else { 42 } }\n"
    ).encode()


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class ConditionTests(unittest.TestCase):
    def test_limit_type_diagnostic_and_recovery(self):
        compiler = Path(os.environ["SPX"]).resolve()
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as root:
            root = Path(root)
            scratch = root / "scratch"
            scratch.mkdir()
            uri = (root / "unsaved.spx").as_uri()
            client = Client(compiler, scratch)
            try:
                client.send(
                    "initialize",
                    {"capabilities": {"general": {"positionEncodings": ["utf-16"]}}},
                    1,
                )
                self.assertEqual(
                    client.receive()["result"]["capabilities"]["positionEncoding"],
                    "utf-16",
                )
                client.send("initialized", {})

                def publication(version, source):
                    message = client.receive()
                    self.assertEqual(
                        message["method"], "textDocument/publishDiagnostics"
                    )
                    self.assertEqual(message["params"]["uri"], uri)
                    self.assertEqual(message["params"]["version"], version)
                    for row in message["params"]["diagnostics"]:
                        self.assertEqual(row["data"]["source"], digest(source))
                        self.assertEqual(row["data"]["version"], version)
                    return message["params"]["diagnostics"]

                def change(version, source):
                    client.send(
                        "textDocument/didChange",
                        {
                            "textDocument": {"uri": uri, "version": version},
                            "contentChanges": [{"text": source.decode()}],
                        },
                    )
                    return publication(version, source)

                accepted = module(" && ".join(["true"] * 1024))
                client.send(
                    "textDocument/didOpen",
                    {
                        "textDocument": {
                            "uri": uri,
                            "languageId": "semaprax",
                            "version": 1,
                            "text": accepted.decode(),
                        }
                    },
                )
                self.assertFalse(
                    any(row["severity"] == 1 for row in publication(1, accepted))
                )

                rejected = module(" && ".join(["true"] * 1025))
                rows = change(2, rejected)
                self.assertTrue(
                    any(
                        row["code"] == "SPX-P207" and row["severity"] == 1
                        for row in rows
                    )
                )
                self.assertFalse(
                    any(row["severity"] == 1 for row in change(3, accepted))
                )

                invalid = module("1")
                rows = change(4, invalid)
                diagnostic = next(row for row in rows if row["code"] == "SPX-T210")
                offset = invalid.index(b"if 1") + 3
                self.assertEqual(diagnostic["severity"], 1)
                self.assertIn("condition must be bool", diagnostic["message"])
                self.assertEqual(diagnostic["data"]["span"], [offset, offset + 1])
                self.assertEqual(
                    diagnostic["range"], Index(invalid).range(offset, offset + 1)
                )

                repaired = module("true")
                client.send(
                    "textDocument/didChange",
                    {
                        "textDocument": {"uri": uri, "version": 5},
                        "contentChanges": [
                            {
                                "range": Index(invalid).range(offset, offset + 1),
                                "text": "true",
                            }
                        ],
                    },
                )
                self.assertFalse(
                    any(row["severity"] == 1 for row in publication(5, repaired))
                )

                # Reject an oversized atomic edit group, then recover with a full snapshot.
                empty = Index(repaired).range(0, 0)
                client.send(
                    "textDocument/didChange",
                    {
                        "textDocument": {"uri": uri, "version": 6},
                        "contentChanges": [{"range": empty, "text": ""}] * 129,
                    },
                )
                self.assertEqual(client.receive()["method"], "window/logMessage")
                client.expect_clear(uri)
                self.assertFalse(
                    any(row["severity"] == 1 for row in change(7, repaired))
                )

                literal = (
                    b'module sample;\n@id("sample.take") fn take(flag: bool) -> bool { flag }\n'
                    b'@id("app.main") fn main() -> i64 { if take(1) { 1 } else { 0 } }\n'
                )
                errors = [d for d in change(8, literal) if d["severity"] == 1]
                self.assertEqual(len(errors), 1)
                self.assertEqual(errors[0]["code"], "SPX-T205")
                self.assertIn("expects bool, received i64", errors[0]["message"])
                at = literal.index(b"take(1)") + len(b"take(")
                self.assertEqual(errors[0]["range"], Index(literal).range(at, at + 1))
                self.assertEqual(errors[0]["data"]["span"], [at, at + 1])
                corrected = literal.replace(b"take(1)", b"take(true)")
                self.assertFalse(any(d["severity"] == 1 for d in change(9, corrected)))

                client.send("shutdown", {}, 2)
                self.assertEqual(
                    client.receive(), {"jsonrpc": "2.0", "id": 2, "result": None}
                )
                client.send("exit")
                self.assertEqual(client.proc.wait(timeout=30), 0)
                self.assertFalse((root / "unsaved.spx").exists())
            finally:
                client.close()


if __name__ == "__main__":
    unittest.main()
