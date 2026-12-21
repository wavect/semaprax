"""Rechecked single-token alternatives under manifest project authority."""

import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

from positions import Index
from project import _decode
import project_completion
from projection import digest
from session import Document
from test_live import Client
from test_project import A, B, MANIFEST, URIS, fixture, raw, setup_server

METHOD = "textDocument/completion"


def snapshot(replacement=None):
    """Construct independent source spans, including an ID after the edit."""
    data = fixture()
    projection = data["projection"]
    text = B
    if replacement:
        text = text.replace(b"plus(", replacement.encode() + b"(")
        call = projection["calls"][0]
        call.update(
            name=replacement,
            end=call["start"] + len(replacement),
            target="local." + replacement,
        )
        projection["functions"][1]["end"] += len(text) - len(B)
    for name in ("alt", "second"):
        ident = "local." + name
        text += f'@id("{ident}") fn {name}(y: i64) -> i64 {{ y }}\r\n'.encode()
        start = text.rindex(b"fn ")
        projection["functions"].append(
            dict(
                doc=1,
                name=name,
                id=ident,
                start=start,
                end=len(text) - 2,
                name_start=start + 3,
                name_end=start + 3 + len(name),
            )
        )
        pos = text.rindex(b"@id(") + 4
        projection["identities"].append(
            dict(
                doc=1,
                kind="declaration_id",
                target=ident,
                start=pos,
                end=pos + len(ident) + 2,
            )
        )
    data["sources"][1].update(source=text.decode(), sha256=digest(text))
    data.update(project_revision=digest(A + text), graph_digest=digest(text))
    return _decode(MANIFEST, 0, raw(data), overlay=True)


class ProjectCompletion(unittest.TestCase):
    def setUp(self):
        self.before = snapshot()
        self.server = setup_server()
        self.server.initialize({})
        self.server.dispatch({"method": "initialized", "params": {}})
        self.project = self.server.project
        self.project.read = Mock(return_value=self.before)
        self.project.check_candidate = Mock(
            side_effect=[snapshot("alt"), snapshot("second")]
        )
        self.project.authenticate_rename = Mock(return_value=True)
        self.doc = Document(self.before.sources[URIS[1]], 7, None, 4)
        self.doc.project = True
        self.server.docs[URIS[1]] = self.doc

    def request(self, version=7, byte=None):
        position = Index(self.doc.source, self.server.encoding).position(
            B.index(b"plus(") + 4 if byte is None else byte
        )
        params = dict(
            textDocument=dict(uri=URIS[1], version=version), position=position
        )
        response = self.server.dispatch(dict(id=9, method=METHOD, params=params))
        return response["result"]

    def test_exact_candidates_and_inputs(self):
        result = self.request()
        self.assertEqual([r["detail"] for r in result], ["local.alt", "local.second"])
        start = B.index(b"plus(")
        span = Index(B, self.server.encoding).range(start, start + 4)
        for item, call in zip(
            result, self.project.check_candidate.call_args_list, strict=True
        ):
            name = item["label"]
            self.assertEqual(
                item,
                dict(
                    label=name,
                    kind=3,
                    detail="local." + name,
                    textEdit=dict(range=span, newText=name),
                ),
            )
            self.assertEqual(call.args[2], snapshot(name).sources)
        self.project.authenticate_rename.assert_called_once_with(
            self.server, self.before
        )

    def test_rejection_omits_only_that_choice(self):
        self.project.check_candidate.side_effect = [None, snapshot("second")]
        self.assertEqual([r["label"] for r in self.request()], ["second"])

    def test_refuse_late_tampering_and_disk_drift(self):
        for what in ("ids", "revision", "sources", "target", "disk", "generation"):
            with self.subTest(what=what):
                last = snapshot("second")
                if what == "ids":
                    last.identities[-1]["end"] -= 1
                elif what == "revision":
                    last.base_revision = digest(b"other")
                elif what == "sources":
                    last.sources[URIS[0]] = A + b" "
                elif what == "target":
                    last.projection["calls"][0]["target"] = "local.alt"
                elif what == "disk":
                    self.project.authenticate_rename.return_value = False
                else:

                    def reopened(*_):
                        self.doc.epoch += 1
                        return True

                    self.project.authenticate_rename.side_effect = reopened
                self.project.check_candidate.side_effect = [snapshot("alt"), last]
                self.assertEqual(self.request(), [])

    def test_early_refusal_and_bounded_work(self):
        self.assertEqual(self.request(version=6), [])
        self.assertEqual(self.request(byte=B.index(b"plus;")), [])
        with patch.object(project_completion, "MAX_CANDIDATE_BYTES", 1):
            self.assertEqual(self.request(), [])
        del self.server.docs[URIS[1]]
        self.assertEqual(self.request(), [])
        self.project.check_candidate.assert_not_called()


@unittest.skipUnless(os.environ.get("SPX"), "SPX required")
class ProjectCompletionLive(unittest.TestCase):
    def test_open_alias_and_closed_providers(self):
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
                client = Client(
                    os.environ["SPX"],
                    Path(scratch),
                    project=root / "semaprax.toml",
                    project_flags=flags,
                )
                try:
                    self.exercise(client, root, encoding)
                finally:
                    client.close()

    def exercise(self, client, root, encoding):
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
        app = root / "src/app.spx"
        core = root / "src/core.spx"
        saved, provider = app.read_bytes(), core.read_bytes()
        doc = dict(uri=app.as_uri())

        def at(data):
            index = Index(data, encoding)
            return ask(
                METHOD,
                textDocument=doc,
                position=index.position(data.index(b"multiply(6") + 2),
            )

        self.assertEqual(at(saved), [])
        source = saved.replace(b"as add;", b"as plus;").replace(b"add(", b"plus(")
        doc["version"] = 1
        client.send(
            "textDocument/didOpen", dict(textDocument=dict(doc, text=source.decode()))
        )
        options = at(source)
        self.assertEqual(
            [(r["label"], r["detail"]) for r in options],
            [
                ("divide", "calculator.divide"),
                ("plus", "calculator.add"),
                ("subtract", "calculator.subtract"),
            ],
        )
        start = source.index(b"multiply(6")
        for row in options:
            self.assertEqual(
                row["textEdit"],
                dict(
                    range=Index(source, encoding).range(start, start + 8),
                    newText=row["label"],
                ),
            )
        # Replay an alternative over the open overlay. The resulting call
        # resolves to the closed provider without changing the saved file.
        applied = source[:start] + b"plus" + source[start + 8 :]
        doc["version"] = 2
        client.send(
            "textDocument/didChange",
            dict(textDocument=doc, contentChanges=[dict(text=applied.decode())]),
        )
        definition = ask(
            "textDocument/definition",
            textDocument=doc,
            position=Index(applied, encoding).position(start),
        )
        self.assertEqual(definition["uri"], core.as_uri())
        self.assertEqual(
            definition["range"]["start"],
            Index(provider, encoding).position(provider.index(b"add(left")),
        )
        doc["version"] = 3
        client.send(
            "textDocument/didChange",
            dict(
                textDocument=doc,
                contentChanges=[dict(text=source.decode() + "\ninvalid")],
            ),
        )
        self.assertEqual(at(source), [])
        self.assertEqual(app.read_bytes(), saved)
        self.assertEqual(core.read_bytes(), provider)
        self.assertIsNone(ask("shutdown"))
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=10), 0)
