"""Controls for editor requests, version binding and bounded framing."""

import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "editor", Path(__file__).with_name("measure.py")
)
e = importlib.util.module_from_spec(spec)
spec.loader.exec_module(e)


class Controls(unittest.TestCase):
    def test_requests_cover_exact_history(self):
        for lang in ("ailang", "semaprax"):
            states, _ = e.f.history(lang)
            for incremental in (False, True) if lang == "semaprax" else (False,):
                uri, initial, updates, tail = e.requests(lang, states, incremental)
                self.assertEqual(len(updates), 32)
                self.assertEqual(
                    initial[0]["params"]["capabilities"]["general"][
                        "positionEncodings"
                    ],
                    ["utf-16"],
                )
                self.assertEqual(
                    updates[0][0]["params"]["textDocument"]["text"], states[0].decode()
                )
                self.assertEqual(tail[0]["method"], "shutdown")
                for i, batch in enumerate(updates):
                    self.assertEqual(batch[0]["params"]["textDocument"]["uri"], uri)
                    self.assertEqual(
                        batch[0]["params"]["textDocument"]["version"], i + 1
                    )
                    if lang == "ailang" and i:
                        self.assertEqual(batch[1]["params"]["text"], states[i].decode())
                    if i:
                        changes = batch[0]["params"]["contentChanges"]
                        if incremental:
                            self.assertEqual(len(changes), 4)
                            before = states[i - 1].decode()
                            for change in changes:

                                def offset(pos):
                                    lines = before.splitlines(keepends=True)
                                    return (
                                        sum(map(len, lines[: pos["line"]]))
                                        + pos["character"]
                                    )

                                a, b = (
                                    offset(change["range"]["start"]),
                                    offset(change["range"]["end"]),
                                )
                                before = before[:a] + change["text"] + before[b:]
                            self.assertEqual(before.encode(), states[i])
                        else:
                            self.assertEqual(changes[0]["text"].encode(), states[i])

    def test_lsp_content_length_counts_utf8_bytes(self):
        frame = e.wire({"text": "é"})
        header, body = frame.split(b"\r\n\r\n", 1)
        self.assertEqual(int(header.split(b": ")[1]), len(body))
        self.assertEqual(
            e.position("a😀b\n猫".encode(), len("a😀b\n猫".encode())),
            {"line": 1, "character": 1},
        )

    def test_version_source_status_and_uri_refuse_drift(self):
        states, _ = e.f.history("semaprax")
        uri = "file:///probe.spx"
        row = {"severity": 1, "data": {"version": 2, "source": e.m.sha(states[1])}}
        message = {
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {"uri": uri, "version": 2, "diagnostics": [row]},
        }
        e.check_diagnostic(message, uri, states[1], 1, "semaprax")
        import copy

        for change in (
            lambda x: x["params"].update(uri="file:///wrong"),
            lambda x: x["params"].update(version=1),
            lambda x: x["params"]["diagnostics"][0]["data"].update(source="stale"),
            lambda x: x["params"].update(diagnostics=[]),
        ):
            bad = copy.deepcopy(message)
            change(bad)
            with self.assertRaises(ValueError):
                e.check_diagnostic(bad, uri, states[1], 1, "semaprax")


if __name__ == "__main__":
    unittest.main()
