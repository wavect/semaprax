"""A rejected manifest overlay needs a checked whole-project repair."""

import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import project_completion
from positions import Index
from project import _decode
from project_arguments import _hole
from projection import digest
from session import Document
from test_live import Client
from test_project import A, B, MANIFEST, URIS, fixture, raw, setup_server

SIGNATURE = "textDocument/signatureHelp"
COMPLETE = "textDocument/completion"
GAP = B.replace(b"42", b"")
FILLED = B.replace(b"42", b"0")
OFFSET = GAP.index(b"plus(") + len(b"plus(")


class ProjectArguments(unittest.TestCase):
    def setUp(self):
        self.install(GAP, OFFSET, FILLED)

    def install(self, source, offset, repaired):
        self.offset = offset
        self.server = setup_server()
        self.server.initialize({})
        self.server.dispatch({"method": "initialized", "params": {}})
        self.project = self.server.project
        self.base = _decode(MANIFEST, 0, raw(fixture()))
        error = dict(
            fixture(),
            status="rejected",
            projection=None,
            project_revision=None,
            graph_digest=None,
            diagnostics=[
                dict(
                    doc=1,
                    code="SPX-P001",
                    message="missing",
                    start=offset,
                    end=offset + 1,
                )
            ],
        )
        error["sources"][1].update(source=source.decode(), sha256=digest(source))
        self.before = _decode(MANIFEST, 1, raw(error), overlay=True)
        self.after = _decode(MANIFEST, 0, raw(fixture((A, repaired))), overlay=True)
        self.project._base = self.base
        self.project._last = self.before
        self.project.read = Mock(return_value=self.before)
        self.project._disk = Mock(return_value=self.base)
        self.project._candidate = Mock(return_value=self.after)
        self.doc = Document(source, 5, None, 3)
        self.doc.project = True
        self.server.docs[URIS[1]] = self.doc

    def request(self, method=COMPLETE, version=5):
        position = Index(self.doc.source, self.server.encoding).position(self.offset)
        params = dict(
            textDocument=dict(uri=URIS[1], version=version), position=position
        )
        return self.server.dispatch(dict(id=7, method=method, params=params))["result"]

    def test_strict_prefix_bounds_and_repaired_sources(self):
        partial = B.replace(b"plus(", b"pl(")
        self.install(partial, partial.index(b"pl(") + 2, B)
        self.assertEqual(self.request(version=4), [])
        self.assertIsNone(self.request(SIGNATURE))
        with patch.object(
            project_completion, "MAX_CANDIDATE_BYTES", len(A) + len(B) - 1
        ):
            self.assertEqual(self.request(), [])
        self.project._candidate.assert_not_called()
        (choice,) = self.request()
        self.assertEqual(choice["label"], "plus")
        self.assertEqual(choice["detail"], "calc.add")
        self.assertEqual(
            self.project._candidate.call_args.args[2], dict(zip(URIS, (A, B)))
        )
        self.assertIs(self.project._last, self.before)
        self.assertEqual(self.doc.source, partial)
        self.assertIsNone(self.before.projection)

    def test_prefix_rejects_stale_and_substituted_results(self):
        partial = B.replace(b"plus(", b"pl(")
        for change in ("disk", "epoch", "source", "call"):
            with self.subTest(change=change):
                self.install(partial, partial.index(b"pl(") + 2, B)
                if change == "disk":
                    other = _decode(MANIFEST, 0, raw(fixture()))
                    other.revision = "changed"
                    self.project._disk.side_effect = [self.base, other]
                elif change == "epoch":

                    def reopened(*_):
                        self.doc.epoch += 1
                        return self.after

                    self.project._candidate.side_effect = reopened
                elif change == "source":
                    self.project._candidate.return_value = self.before
                else:
                    self.after.projection["calls"][0]["target"] = "other"
                self.assertEqual(self.request(), [])
                self.project._candidate.assert_called_once()

    def test_prefix_requires_complete_identifier_before_arguments(self):
        for marked in (b"pl|us(", b"// pl|(", b'"pl|("', b"pl|;", b"42|(", b"pl |("):
            with self.subTest(marked=marked), self.assertRaises(ValueError):
                project_completion._prefix(
                    marked.replace(b"|", b""), marked.index(b"|")
                )

    def test_return_only_confirmed_slot(self):
        self.assertEqual(self.request(SIGNATURE)["activeParameter"], 0)
        (item,) = self.request()
        self.assertEqual(
            item["textEdit"],
            dict(
                newText="0",
                range=Index(GAP, self.server.encoding).range(OFFSET, OFFSET),
            ),
        )
        self.assertEqual(
            self.project._candidate.call_args.args[2], dict(zip(URIS, (A, FILLED)))
        )
        self.assertIs(self.project._last, self.before)
        self.assertEqual(self.doc.source, GAP)
        self.assertIsNone(self.before.projection)

    def test_refuse_substitution_stale_and_rejection(self):
        self.assertEqual(self.request(version=4), [])
        self.project._candidate.assert_not_called()
        self.project._candidate.return_value = self.before
        self.assertIsNone(self.request(SIGNATURE))
        self.assertIsNone(self.project._base)

    def test_no_result_on_source_or_identity_drift(self):
        self.after.projection["calls"][0]["target"] = "app.😀"
        self.assertEqual(self.request(), [])
        self.project._candidate.return_value = self.base
        self.assertEqual(self.request(), [])
        self.assertIsNone(self.project._base)

    def test_detect_reopened_member_even_with_identical_text(self):
        def recheck(*_):
            self.doc.epoch += 1
            return self.after

        self.project._candidate.side_effect = recheck
        self.assertIsNone(self.request(SIGNATURE))
        self.assertEqual(self.request(), [])

    def test_final_disk_recheck(self):
        other = _decode(MANIFEST, 0, raw(fixture()))
        other.revision = "changed"
        self.project._disk.side_effect = [self.base, other]
        self.assertEqual(self.request(), [])

    def test_empty_slots_only(self):
        for prefix, suffix in [
            (b"plus(", b"42)"),
            (b"plus(2", b")"),
            (b"plus( // comment", b"\n)"),
            (b"plus(" * 5, b"}"),
            (b"plus(1, ", b"))"),
            (b"plus([", b"])"),
        ]:
            with (
                self.subTest(prefix=prefix, suffix=suffix),
                self.assertRaises(ValueError),
            ):
                _hole(prefix + suffix, len(prefix))


@unittest.skipUnless(os.environ.get("SPX"), "SPX required")
class RepairLive(unittest.TestCase):
    def test_nested_import_and_provider_overlay(self):
        sample = Path(__file__).resolve().parents[2] / "examples/calculator-project"
        for encoding, flags in (
            ("utf-8", ()),
            ("utf-16", ("--project-session",)),
            ("utf-32", ("--project-session", "--project-wide", "--project-contracts")),
        ):
            with (
                self.subTest(encoding=encoding),
                tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as scratch,
            ):
                root = Path(scratch) / "checked project"
                (root / "src").mkdir(parents=True)
                for path in (
                    "semaprax.toml",
                    "src/app.spx",
                    "src/core.spx",
                    "src/tests.spx",
                ):
                    (root / path).write_bytes((sample / path).read_bytes())
                app = root / "src/app.spx"
                app.write_bytes(
                    app.read_bytes()
                    .replace(b"as subtract;", b"as minus;")
                    .replace(b"subtract(", b"minus(")
                )
                client = Client(
                    os.environ["SPX"],
                    Path(scratch),
                    project=root / "semaprax.toml",
                    project_flags=flags,
                )
                try:
                    self.exercise(client, app, root / "src/core.spx", encoding)
                finally:
                    client.close()

    def exercise(self, client, app, core, encoding):
        serial = 0

        def ask(method, **params):
            nonlocal serial
            serial += 1
            client.send(method, params, serial)
            reply = client.receive()
            self.assertEqual(reply.get("id"), serial, reply)
            self.assertIn("result", reply)
            return reply["result"]

        ask(
            "initialize",
            capabilities=dict(
                general=dict(positionEncodings=[encoding]),
                textDocument=dict(diagnostic={}),
            ),
        )
        client.send("initialized", {})
        saved, provider = app.read_bytes(), core.read_bytes()
        doc = dict(uri=app.as_uri(), version=0)

        def update(data):
            doc["version"] += 1
            if doc["version"] == 1:
                client.send(
                    "textDocument/didOpen",
                    dict(textDocument=dict(doc, text=data.decode())),
                )
            else:
                client.send(
                    "textDocument/didChange",
                    dict(textDocument=doc, contentChanges=[dict(text=data.decode())]),
                )

        def gap(marked):
            source = marked.replace(b"|", b"")
            needle = marked.index(b"|")
            update(source)
            pos = Index(source, encoding).position(needle)
            return source, needle, dict(textDocument=doc, position=pos)

        partial, offset, request = gap(saved.replace(b"multiply(", b"m|("))
        choices = ask(COMPLETE, **request)
        self.assertEqual(
            [(item["label"], item["detail"]) for item in choices],
            [("minus", "calculator.subtract"), ("multiply", "calculator.multiply")],
        )
        replacement = choices[0]["textEdit"]
        self.assertEqual(
            replacement,
            dict(
                range=Index(partial, encoding).range(offset - 1, offset),
                newText="minus",
            ),
        )
        self.assertIsNone(ask("textDocument/definition", **request))
        edited = (
            partial[: offset - 1] + replacement["newText"].encode() + partial[offset:]
        )
        update(edited)
        location = ask(
            "textDocument/definition",
            textDocument=doc,
            position=Index(edited, encoding).position(offset),
        )
        self.assertEqual(location["uri"], core.as_uri())
        for marked in (b"mul|(6)", b"mul|(missing, 7)", b"sub|(6, 7)", b"mu|lt(6, 7)"):
            _, _, request = gap(saved.replace(b"multiply(6, 7)", marked))
            self.assertEqual(ask(COMPLETE, **request), [])

        broken = saved.replace(b", 2))", b", |")
        source, offset, request = gap(broken)
        help_result = ask(SIGNATURE, **request)
        self.assertEqual(help_result["activeParameter"], 1)
        self.assertEqual(
            help_result["signatures"][0]["documentation"], "calculator.subtract"
        )
        self.assertEqual(
            help_result["signatures"][0]["label"], "minus(left: i64, right: i64) -> i64"
        )
        self.assertIsNone(
            ask(
                "textDocument/definition",
                textDocument=doc,
                position=Index(source, encoding).position(source.index(b"minus(")),
            )
        )
        overlay = provider.replace(b"right", b"rhs")
        client.send(
            "textDocument/didOpen",
            dict(
                textDocument=dict(uri=core.as_uri(), version=1, text=overlay.decode())
            ),
        )
        (item,) = ask(COMPLETE, **request)
        self.assertIn("rhs: i64", item["detail"])
        self.assertIn("Example", item["documentation"])
        self.assertEqual(
            item["textEdit"],
            dict(newText="0))", range=Index(source, encoding).range(offset, offset)),
        )
        repaired = (
            source[:offset] + item["textEdit"]["newText"].encode() + source[offset:]
        )
        update(repaired)
        location = ask(
            "textDocument/definition",
            textDocument=doc,
            position=Index(repaired, encoding).position(repaired.index(b"minus(")),
        )
        self.assertEqual(location["uri"], core.as_uri())
        for marked, expected in [(b"multiply(|, 7)", "0"), (b"multiply(|)", "0, 0")]:
            _, _, request = gap(saved.replace(b"multiply(6, 7)", marked))
            (choice,) = ask(COMPLETE, **request)
            self.assertEqual(choice["textEdit"]["newText"], expected)
        _, _, request = gap(broken.replace(b"6, 7", b"6, missing"))
        self.assertEqual(ask(COMPLETE, **request), [])
        self.assertIsNone(ask(SIGNATURE, **request))
        self.assertEqual(app.read_bytes(), saved)
        self.assertEqual(core.read_bytes(), provider)
        self.assertIsNone(ask("shutdown"))
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=10), 0)
