"""Read-only navigation over the compiler's checked value occurrences."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from actions import _resident
import navigation
from positions import Index
from projection import digest
from test_live import Client

SOURCE = """module demo; // 😀 value
@id("demo.text") fn text() -> string { "value" }
@id("demo.first") fn first(value: i64) -> i64
    requires value >= 0
    ensures result == value
{ let other = value; if true { let inner = other; inner } else { value } }
@id("demo.second") fn second(value: i64) -> i64 { value }
@id("demo.main") fn main() -> i64 { first(1) + second(2) }
""".replace("\n", "\r\n").encode()
VALUE = [m.start() for m in re.finditer(rb"\bvalue\b", SOURCE)]
ID = "declaration:10:demo.first:value:param:1:0"


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class LocalReferences(unittest.TestCase):
    def test_compiler_profile(self):
        def query(source, *args):
            return subprocess.run(
                [
                    os.environ["SPX"],
                    "editor-buffer",
                    "local-references",
                    *map(str, args),
                ],
                input=source,
                capture_output=True,
                timeout=15,
            )

        for offset in VALUE[2:7]:
            output = query(SOURCE, offset + 2)
            self.assertEqual(output.returncode, 0, output.stderr)
            envelope = json.loads(output.stdout)
            self.assertEqual(envelope["source_sha256"], digest(SOURCE))
            self.assertEqual(envelope["operation"], "local-references")
            self.assertEqual(
                envelope["projection"],
                dict(
                    target=ID,
                    name="value",
                    sites=[
                        dict(start=i, end=i + 5, declaration=i == VALUE[2])
                        for i in VALUE[2:7]
                    ],
                ),
            )
        shadow = SOURCE.replace(b"inner", b"value")
        for source, offset in [
            (SOURCE, VALUE[0]),
            (SOURCE, VALUE[1]),
            (SOURCE, SOURCE.index("😀".encode()) + 1),
            (SOURCE, len(SOURCE)),
            (shadow, VALUE[2]),
            (b"\xff", 0),
            (b"x" * ((1 << 20) + 1), 0),
        ]:
            output = query(source, offset)
            self.assertEqual((output.returncode, output.stdout), (1, b""))
        for args in [(), ("-1",), (VALUE[2], "replacement")]:
            output = query(SOURCE, *args)
            self.assertEqual((output.returncode, output.stdout), (2, b""))

    def test_live_unsaved(self):
        for encoding in ("utf-8", "utf-16"):
            with self.subTest(encoding=encoding), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                scratch = root / "scratch"
                scratch.mkdir()
                file = root / "unsaved.spx"
                uri = file.as_uri()
                index = Index(SOURCE, encoding)
                client = Client(Path(os.environ["SPX"]).resolve(), scratch)
                try:
                    client.send(
                        "initialize",
                        {
                            "capabilities": {
                                "general": {"positionEncodings": [encoding]}
                            }
                        },
                        1,
                    )
                    self.assertIn("result", client.receive())
                    client.send("initialized", {})
                    client.send(
                        "textDocument/didOpen",
                        dict(
                            textDocument=dict(uri=uri, version=4, text=SOURCE.decode())
                        ),
                    )
                    self.assertEqual(client.receive()["params"]["version"], 4)
                    serial = 1

                    def request(method, offset, include=False, version=4):
                        nonlocal serial
                        serial += 1
                        params = dict(
                            textDocument=dict(uri=uri, version=version),
                            position=index.position(offset),
                        )
                        if method == "references":
                            params["context"] = dict(includeDeclaration=include)
                        client.send("textDocument/" + method, params, serial)
                        response = client.receive()
                        self.assertEqual(response["id"], serial)
                        return response["result"]

                    def loc(i):
                        return dict(uri=uri, range=index.range(i, i + 5))

                    self.assertEqual(request("definition", VALUE[5]), loc(VALUE[2]))
                    self.assertEqual(request("definition", VALUE[-1]), loc(VALUE[-2]))
                    self.assertEqual(
                        request("definition", SOURCE.rindex(b"inner")),
                        loc(SOURCE.index(b"inner")),
                    )
                    self.assertEqual(
                        request("definition", SOURCE.rindex(b"first")),
                        loc(SOURCE.index(b"first(")),
                    )
                    for include in (True, False):
                        self.assertEqual(
                            request("references", VALUE[4], include),
                            [loc(i) for i in VALUE[2 if include else 3 : 7]],
                        )
                    self.assertEqual(
                        request("documentHighlight", VALUE[3]),
                        [
                            dict(kind=3 if i == VALUE[2] else 2, range=loc(i)["range"])
                            for i in VALUE[2:7]
                        ],
                    )
                    self.assertEqual(request("references", VALUE[3], 1), [])
                    self.assertEqual(request("references", VALUE[3], True, 3), [])
                    self.assertIsNone(request("definition", VALUE[0]))
                    self.assertEqual(request("documentHighlight", VALUE[1]), [])
                    self.assertFalse(file.exists())
                finally:
                    client.close()


class ReceiptChecks(unittest.TestCase):
    def test_forged_and_stale(self):
        a, b = VALUE[2:4]
        decl = dict(start=a, end=a + 5, declaration=True)
        use = dict(start=b, end=b + 5, declaration=False)
        good = dict(target=ID, name="value", sites=[decl, use])
        envelope = dict(
            schema="semaprax.editor-buffer.v1",
            operation="local-references",
            source_sha256=digest(SOURCE),
            projection=good,
        )
        params = dict(position=Index(SOURCE).position(b))
        with tempfile.TemporaryDirectory() as temp:
            worker = SimpleNamespace(
                compiler=Path(sys.executable).resolve(), scratch=Path(temp)
            )

            def answer(doc, method="definition"):
                with patch.object(
                    _resident,
                    "invoke",
                    return_value=(0, json.dumps(doc).encode() + b"\n"),
                ):
                    return navigation.local_answer(
                        worker,
                        SOURCE,
                        "utf-16",
                        "file:///f",
                        "textDocument/" + method,
                        dict(params, context=dict(includeDeclaration=True)),
                    )

            self.assertIsNotNone(answer(envelope))
            self.assertEqual(len(answer(envelope, "references")), 2)
            with patch.object(navigation, "MAX_BODY", 12):
                self.assertEqual(answer(envelope, "references"), [])
            self.assertIsNone(
                answer(dict(envelope, source_sha256=digest(SOURCE + b" ")))
            )
            self.assertIsNone(answer(dict(envelope, operation="local-rename")))
            for bad in [
                dict(good, target="unscoped"),
                dict(good, target=ID + "1"),
                dict(good, name="valu"),
                *[
                    dict(good, sites=rows)
                    for rows in (
                        [decl],
                        [use],
                        [use, decl],
                        [decl, use, use],
                        [decl, dict(use, declaration=True)],
                        [decl, dict(use, declaration=0)],
                        [dict(decl, start=True), use],
                        [decl, dict(use, end=b + 4)],
                    )
                ],
            ]:
                self.assertIsNone(answer(dict(envelope, projection=bad)))
