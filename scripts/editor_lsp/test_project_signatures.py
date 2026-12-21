"""Parameter assistance over checked manifest snapshots and live overlays."""

import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import module_signatures
from positions import Index
import project
from test_live import Client
from test_project import A, B, MANIFEST, URIS, fixture, raw

SIGNATURE = "textDocument/signatureHelp"
HINTS = "textDocument/inlayHint"


class ProjectArguments(unittest.TestCase):
    def answer(self, snapshot, encoding, **params):
        return module_signatures.answer(
            {},
            snapshot.projection,
            encoding,
            URIS[1],
            SIGNATURE if "position" in params else HINTS,
            {"textDocument": {"uri": URIS[1]}, **params},
            project=snapshot,
        )

    def test_positions_bounds_and_tamper(self):
        snapshot = project._decode(MANIFEST, 0, raw(fixture()))
        start = B.index(b"42")
        for encoding in ("utf-8", "utf-16", "utf-32"):
            index = Index(B, encoding)
            pos = index.position(start)
            span = index.range(start, start + 1)
            self.assertEqual(
                self.answer(snapshot, encoding, range=span),
                [dict(position=pos, label="x:", kind=2, paddingRight=True)],
            )
            self.assertEqual(
                self.answer(snapshot, encoding, range=index.range(0, start)), []
            )
            self.assertEqual(
                self.answer(snapshot, encoding, position=pos)["activeParameter"], 0
            )
            with patch.object(module_signatures, "MAX_HINTS", 0):
                self.assertEqual(self.answer(snapshot, encoding, range=span), [])
            bad = {"line": True, "character": 0}
            self.assertIsNone(self.answer(snapshot, encoding, position=bad))
            self.assertEqual(
                self.answer(snapshot, encoding, range=dict(start=bad, end=pos)), []
            )
        snapshot.projection["calls"][0]["target"] = "app.😀"
        self.assertIsNone(self.answer(snapshot, encoding, position=pos))
        self.assertEqual(self.answer(snapshot, encoding, range=span), [])
        snapshot = project._decode(MANIFEST, 0, raw(fixture()))
        snapshot.sources[URIS[0]] = A.replace(b"x:", b"y:")
        self.assertIsNone(self.answer(snapshot, encoding, position=pos))
        self.assertEqual(self.answer(snapshot, encoding, range=span), [])

    def test_nested_builtin_is_not_the_surrounding_call(self):
        source = B.replace(b"42", b"i64_from_u8(42u8)")
        snapshot = project._decode(MANIFEST, 0, raw(fixture((A, source))))
        index = Index(source, "utf-16")
        before = index.position(source.index(b"i64_from"))
        within = index.position(source.index(b"42u8"))
        self.assertEqual(
            self.answer(snapshot, "utf-16", position=before)["signatures"][0]["label"],
            "plus(x: i64) -> i64",
        )
        self.assertIsNone(self.answer(snapshot, "utf-16", position=within))


@unittest.skipUnless(os.environ.get("SPX"), "SPX required")
class ProjectArgumentsLive(unittest.TestCase):
    def test_closed_alias_nested_calls_drift_and_overlays(self):
        sample = Path(__file__).resolve().parents[2] / "examples/calculator-project"
        for encoding, flags in (
            ("utf-8", ()),
            ("utf-16", ("--project-session",)),
            ("utf-32", ("--project-session", "--project-wide", "--project-contracts")),
        ):
            with (
                self.subTest(encoding=encoding),
                tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as temp,
            ):
                root = Path(temp) / "checked project"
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
                    .replace(b"as add;", b"as plus;")
                    .replace(b"add(", b"plus(")
                )
                client = Client(
                    os.environ["SPX"],
                    Path(temp),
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

        caps = ask(
            "initialize",
            capabilities=dict(
                general=dict(positionEncodings=[encoding]),
                textDocument=dict(diagnostic={}),
            ),
        )["capabilities"]
        self.assertTrue(caps["inlayHintProvider"])
        self.assertEqual(caps["positionEncoding"], encoding)
        client.send("initialized", {})
        data, provider = app.read_bytes(), core.read_bytes()
        index = Index(data, encoding)
        doc = dict(uri=app.as_uri())
        whole = index.range(0, len(data))

        def signature(token):
            return ask(
                SIGNATURE, textDocument=doc, position=index.position(data.index(token))
            )

        def hints():
            return ask(HINTS, textDocument=doc, range=whole)

        outer = signature(b"subtract(divide")
        self.assertEqual(outer["activeParameter"], 1)
        self.assertEqual(outer["signatures"][0]["documentation"], "calculator.add")
        self.assertEqual(
            outer["signatures"][0]["label"], "plus(left: i64, right: i64) -> i64"
        )
        inner = signature(b"7)")
        self.assertEqual(inner["activeParameter"], 1)
        self.assertEqual(inner["signatures"][0]["documentation"], "calculator.multiply")
        self.assertEqual(signature(b"4, 2")["activeParameter"], 0)
        self.assertIsNone(signature(b"as plus;"))
        initial = hints()
        self.assertEqual(len(initial), 8)
        self.assertEqual(
            [h["position"] for h in initial],
            [
                index.position(data.index(t))
                for t in (
                    b"multiply(6",
                    b"6,",
                    b"7)",
                    b"subtract(divide",
                    b"divide(4",
                    b"4, 2",
                    b"2),",
                    b"2))",
                )
            ],
        )
        start, end = data.index(b"7)"), data.index(b"4, 2")
        self.assertEqual(
            ask(HINTS, textDocument=doc, range=index.range(start, end)), initial[2:5]
        )
        doc["version"] = 1
        self.assertIsNone(signature(b"7)"))
        self.assertEqual(hints(), [])
        client.send(
            "textDocument/didOpen", dict(textDocument=dict(doc, text=data.decode()))
        )
        self.assertEqual(hints(), initial)
        doc["version"] = 2
        self.assertEqual(hints(), [])
        self.assertIsNone(signature(b"7)"))
        doc["version"] = 1

        # A closed provider can change without a watcher notification.
        disk = provider.replace(b"right", b"rhs")
        core.write_bytes(disk)
        self.assertEqual(hints()[2]["label"], "rhs:")
        self.assertIn("rhs: i64", signature(b"7)")["signatures"][0]["label"])
        overlay = provider.replace(b"right", b"other")
        client.send(
            "textDocument/didOpen",
            dict(
                textDocument=dict(uri=core.as_uri(), version=1, text=overlay.decode())
            ),
        )
        self.assertEqual(hints()[2]["label"], "other:")
        self.assertIn("other: i64", signature(b"7)")["signatures"][0]["label"])
        client.send(
            "textDocument/didChange",
            dict(
                textDocument=dict(uri=core.as_uri(), version=2),
                contentChanges=[dict(text="not a checked project")],
            ),
        )
        self.assertEqual(hints(), [])
        self.assertIsNone(signature(b"7)"))
        self.assertEqual(core.read_bytes(), disk)
        self.assertIsNone(ask("shutdown"))
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=10), 0)
