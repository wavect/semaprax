"""Parse-only helper binding and conservative rejection controls."""

import os
import tempfile
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import parse_advisory
from wire import compact

SOURCE = '// 🐝\nmodule x;\n@id("x.f") fn f() -> i64 { 42; missing }\n'.encode()
START = SOURCE.index(b"42")


def response(source=SOURCE, status="parsed", spans=None):
    return (
        compact(
            dict(
                schema="semaprax.editor-parse-advisory.v1",
                source=source.decode(),
                status=status,
                spans=[[START, START + 2]] if spans is None else spans,
            )
        )
        + b"\n"
    )


class Advisory(unittest.TestCase):
    def analyze(self, response_bytes):
        helper = object.__new__(parse_advisory.Helper)
        with patch("parse_advisory._exchange", return_value=response_bytes):
            return parse_advisory.analyze(helper, "/tmp", SOURCE)

    def test_exact_bytes_and_ranges(self):
        (row,) = self.analyze(response())
        self.assertEqual(row["code"], "SPX-EDITOR-PARSE001")
        self.assertEqual(
            (row["location"]["start"], row["location"]["end"]), (START, START + 2)
        )
        self.assertEqual(self.analyze(response(status="parse_error", spans=[])), [])
        for raw in (
            compact(
                dict(
                    schema="semaprax.editor-parse-advisory.v1",
                    source=None,
                    status="parsed",
                    spans=[],
                )
            ),
            response(source=SOURCE + b" "),
            response(spans=[[4, 5]]),
            response(spans=[[START, START + 2]] * 2),
            response(status="parse_error"),
            response(status="limit", spans=[]),
        ):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                self.analyze(raw)

    def test_server_keeps_compiler_errors_and_does_not_create_checked_review(self):
        from session import Server

        err = dict(
            severity="error",
            code="SPX-T203",
            message="unknown name",
            path=None,
            location=None,
            help=None,
        )
        worker = SimpleNamespace(
            scratch=Path("/tmp"),
            _check_review_indexed=lambda source: (([err], None, []), None),
        )
        with patch("parse_advisory.Helper"):
            server = Server(worker, resident_lint=True, parse_advisory="/helper")
        advisory = dict(
            severity="warning",
            code="SPX-EDITOR-PARSE001",
            message="parse-only advisory: discarded scalar literal",
            path=None,
            location=dict(start=START, end=START + 2, line=3, column=1),
            help=None,
        )
        with patch("parse_advisory.analyze", return_value=[advisory]):
            packet = server.sync(
                "textDocument/didOpen",
                dict(
                    textDocument=dict(uri="untitled:x", version=1, text=SOURCE.decode())
                ),
            )
        self.assertEqual(
            [x["code"] for x in packet["params"]["diagnostics"]],
            ["SPX-T203", "SPX-EDITOR-PARSE001"],
        )
        self.assertIsNone(server.docs["untitled:x"].review)

    @unittest.skipUnless(
        os.getenv("SPX_PARSE_ADVISORY") and os.getenv("SPX"),
        "compiler and helper required",
    )
    def test_live_advisory_only_on_semantic_failure(self):
        from test_live import Client

        uri = "untitled:discard"
        original = None
        for enabled in (False, True):
            with tempfile.TemporaryDirectory() as root:
                flags = ["--resident-lint"]
                if enabled:
                    flags += ["--parse-advisory", os.environ["SPX_PARSE_ADVISORY"]]
                client = Client(os.environ["SPX"], root, project_flags=flags)
                try:
                    client.send("initialize", dict(capabilities={}), 1)
                    self.assertIn("result", client.receive())
                    client.send("initialized", {})
                    invalid = (
                        'module x; @id("x.main") fn main() -> i64 { true; missing }'
                    )
                    doc = dict(uri=uri, version=1, text=invalid, languageId="semaprax")
                    client.send("textDocument/didOpen", dict(textDocument=doc))
                    rows = client.receive()["params"]["diagnostics"]
                    self.assertTrue(any(r["severity"] == 1 for r in rows), rows)
                    findings = [r for r in rows if r["code"] == "SPX-EDITOR-PARSE001"]
                    self.assertEqual(len(findings), int(enabled), rows)
                    if enabled:
                        self.assertEqual(
                            [r for r in rows if r not in findings], original
                        )
                        self.assertNotIn("lintEpoch", findings[0]["data"])
                    else:
                        original = rows
                    for version, text in enumerate(
                        [invalid.replace("missing", "0"), invalid[:-1]], 2
                    ):
                        client.send(
                            "textDocument/didChange",
                            dict(
                                textDocument=dict(uri=uri, version=version),
                                contentChanges=[dict(text=text)],
                            ),
                        )
                        rows = client.receive()["params"]["diagnostics"]
                        self.assertFalse(
                            any(r["code"].startswith("SPX-EDITOR-PARSE") for r in rows),
                            rows,
                        )
                finally:
                    client.close()

    def test_helper_identity_and_bounded_streams(self):
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as root:
            path = Path(root) / "helper"
            path.write_text("#!/bin/sh\nprintf '%s' '" + "x" * 1024 + "'\n")
            path.chmod(0o700)
            helper = parse_advisory.Helper(str(path))
            path.write_text("#!/bin/sh\nexit 0\n")
            with self.assertRaises(ValueError):
                parse_advisory._exchange(helper, root, b"")
            path.write_text("#!/bin/sh\nexec /usr/bin/yes x\n")
            helper = parse_advisory.Helper(str(path))
            with self.assertRaises(ValueError):
                parse_advisory._exchange(helper, root, b"")
            path.write_text("#!/bin/sh\necho bad >&2\n")
            helper = parse_advisory.Helper(str(path))
            with self.assertRaises(ValueError):
                parse_advisory._exchange(helper, root, b"")

    def test_literal_span_cannot_select_identifier_or_partial_number(self):
        for start, end in (
            (SOURCE.index(b"missing"), SOURCE.index(b"missing") + 7),
            (START, START + 1),
        ):
            with self.assertRaises(ValueError):
                self.analyze(response(spans=[[start, end]]))

    def test_new_versions_keep_utf16_ranges_and_source_bindings(self):
        from session import Server

        err = dict(
            severity="error",
            code="SPX-T203",
            message="unknown name",
            path=None,
            location=None,
            help=None,
        )
        worker = SimpleNamespace(
            scratch=Path("/tmp"),
            _check_review_indexed=lambda source: (([err], None, []), None),
        )
        with patch("parse_advisory.Helper"):
            server = Server(worker, resident_lint=True, parse_advisory="/helper")
        server.encoding = "utf-16"

        def advisory(helper, scratch, source):
            start = source.index(b"42")
            return [
                dict(
                    severity="warning",
                    code="SPX-EDITOR-PARSE001",
                    message="advisory",
                    path=None,
                    location=dict(start=start, end=start + 2, line=1, column=1),
                    help=None,
                )
            ]

        first = 'module x; @id("x.🐝") fn f() -> i64 { 42; missing }'
        changed = "// 🐝\n" + first
        with patch("parse_advisory.analyze", side_effect=advisory):
            server.sync(
                "textDocument/didOpen",
                dict(textDocument=dict(uri="untitled:x", version=1, text=first)),
            )
            packet = server.sync(
                "textDocument/didChange",
                dict(
                    textDocument=dict(uri="untitled:x", version=2),
                    contentChanges=[dict(text=changed)],
                ),
            )
        finding = packet["params"]["diagnostics"][1]
        self.assertEqual(finding["data"]["version"], 2)
        self.assertEqual(
            finding["data"]["source"], __import__("projection").digest(changed.encode())
        )
        self.assertEqual(
            finding["range"]["start"],
            {
                "line": 1,
                "character": len(first[: first.index("42")].encode("utf-16-le")) // 2,
            },
        )

    @unittest.skipUnless(
        os.environ.get("SPX_PARSE_ADVISORY"), "compiled helper required"
    )
    def test_real_parser_on_invalid_semantics_and_syntax(self):
        helper = parse_advisory.Helper(os.environ["SPX_PARSE_ADVISORY"])
        scratch = os.environ["TMPDIR"]
        rows = parse_advisory.analyze(helper, scratch, SOURCE)
        self.assertEqual(
            [(r["location"]["start"], r["location"]["end"]) for r in rows],
            [(START, START + 2)],
        )
        nested = (
            b'module x; @id("x.f") fn f() -> i64 { if true { 42; missing } else { 0 } }'
        )
        rows = parse_advisory.analyze(helper, scratch, nested)
        self.assertEqual(
            [nested[r["location"]["start"] : r["location"]["end"]] for r in rows],
            [b"42"],
        )
        for src in (
            b'module x; @id("x.f") fn f() -> i64 { "42;"; missing }',
            b'module x; @id("x.f") fn f() -> i64 { // 42;\n missing }',
            b'module x; @id("x.f") fn f() -> i64 { 42;',
        ):
            self.assertEqual(parse_advisory.analyze(helper, scratch, src), [])
