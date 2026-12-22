"""Replay checked LSP workspace edits against unsaved and closed Project files."""

import os
from pathlib import Path
import tempfile
import unittest

from positions import Index
from test_live import Client

PREPARE = "textDocument/prepareRename"
RENAME = "textDocument/rename"


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class ProjectRenameLive(unittest.TestCase):
    def test_require_every_edited_member_and_preserve_distinct_aliases(self):
        compiler = Path(os.environ["SPX"]).resolve()
        sample = Path(__file__).resolve().parents[2] / "examples/calculator-project"
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as temp:
            root = Path(temp) / "rename #1"
            (root / "src").mkdir(parents=True)
            scratch = Path(temp) / "scratch"
            scratch.mkdir()
            for filename in [
                "semaprax.toml",
                "src/core.spx",
                "src/tests.spx",
                "src/app.spx",
            ]:
                (root / filename).write_bytes((sample / filename).read_bytes())
            for encoding in ("utf-16", "utf-8"):
                with self.subTest(encoding=encoding):
                    client = Client(compiler, scratch, project=root / "semaprax.toml")
                    try:
                        self.exercise(client, root, encoding)
                    finally:
                        client.close()
                    for name in ("app", "core", "tests"):
                        path = f"src/{name}.spx"
                        self.assertEqual(
                            (root / path).read_bytes(), (sample / path).read_bytes()
                        )

    def test_opt_in_mixed_project_rename(self):
        compiler = Path(os.environ["SPX"]).resolve()
        sample = Path(__file__).resolve().parents[2] / "examples/calculator-project"
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as temp:
            root = Path(temp) / "project"
            (root / "src").mkdir(parents=True)
            scratch = Path(temp) / "scratch"
            scratch.mkdir()
            for name in (
                "semaprax.toml",
                "src/core.spx",
                "src/app.spx",
                "src/tests.spx",
            ):
                (root / name).write_bytes((sample / name).read_bytes())
            for encoding in ("utf-8", "utf-16"):
                flags = ("--project-session",) if encoding == "utf-16" else ()
                client = Client(
                    compiler,
                    scratch,
                    project=root / "semaprax.toml",
                    project_flags=flags,
                )
                try:
                    client.send(
                        "initialize",
                        {
                            "capabilities": {
                                "general": {"positionEncodings": [encoding]},
                                "workspace": {
                                    "workspaceEdit": {"documentChanges": True}
                                },
                            },
                            "initializationOptions": {
                                "semaprax": {"closedFileRename": True}
                            },
                        },
                        1,
                    )
                    self.assertIn("result", client.receive())
                    client.send("initialized", {})
                    core = root / "src/core.spx"
                    source = "// unsaved 😀 add\n".encode() + core.read_bytes()
                    client.send(
                        "textDocument/didOpen",
                        {
                            "textDocument": {
                                "uri": core.as_uri(),
                                "version": 3,
                                "text": source.decode(),
                            }
                        },
                    )
                    client.receive()
                    position = Index(source, encoding).position(
                        source.index(b"fn add(") + 3
                    )
                    client.send(
                        RENAME,
                        {
                            "textDocument": {"uri": core.as_uri(), "version": 3},
                            "position": position,
                            "newName": "increase",
                        },
                        2,
                    )
                    result = client.receive()["result"]
                    changes = {
                        row["textDocument"]["uri"]: row
                        for row in result["documentChanges"]
                    }
                    self.assertEqual(
                        changes[core.as_uri()]["textDocument"]["version"], 3
                    )
                    self.assertIsNone(
                        changes[(root / "src/app.spx").as_uri()]["textDocument"][
                            "version"
                        ]
                    )
                    self.assertIsNone(
                        changes[(root / "src/tests.spx").as_uri()]["textDocument"][
                            "version"
                        ]
                    )
                    for name in ("src/core.spx", "src/app.spx", "src/tests.spx"):
                        self.assertEqual(
                            (root / name).read_bytes(), (sample / name).read_bytes()
                        )
                        path = root / name
                        original = source if path == core else path.read_bytes()
                        index = Index(original, encoding)
                        edited = original
                        for item in reversed(changes[path.as_uri()]["edits"]):
                            start = index.offset(item["range"]["start"])
                            end = index.offset(item["range"]["end"])
                            edited = (
                                edited[:start] + item["newText"].encode() + edited[end:]
                            )
                        expected = original.replace(b"add(", b"increase(").replace(
                            b"as add;", b"as increase;"
                        )
                        self.assertEqual(edited, expected)
                    # A collision in a closed consumer is located with a null version.
                    client.send(
                        RENAME,
                        {
                            "textDocument": {"uri": core.as_uri(), "version": 3},
                            "position": position,
                            "newName": "divide",
                        },
                        3,
                    )
                    conflict = client.receive()["error"]
                    self.assertEqual(conflict["code"], -32803)
                    # Provider declaration conflicts first, so exercise a consumer-only alias.
                    self.assertEqual(conflict["data"]["textDocument"]["version"], 3)
                    app = root / "src/app.spx"
                    app_source = (
                        app.read_bytes()
                        .replace(b"as subtract;", b"as increase;")
                        .replace(b"subtract(divide", b"increase(divide")
                    )
                    app.write_bytes(app_source)
                    client.send(
                        RENAME,
                        {
                            "textDocument": {"uri": core.as_uri(), "version": 3},
                            "position": position,
                            "newName": "increase",
                        },
                        4,
                    )
                    conflict = client.receive()["error"]
                    self.assertEqual(
                        conflict["data"]["textDocument"],
                        {"uri": app.as_uri(), "version": None},
                    )
                    self.assertEqual(conflict["data"]["kind"], "import")
                    # A distinct alias is untouched by a provider rename.
                    alias_source = (
                        (sample / "src/app.spx")
                        .read_bytes()
                        .replace(b"as add;", b"as plus;")
                        .replace(b"add(multiply", b"plus(multiply")
                    )
                    app.write_bytes(alias_source)
                    client.send(
                        RENAME,
                        {
                            "textDocument": {"uri": core.as_uri(), "version": 3},
                            "position": position,
                            "newName": "increase",
                        },
                        5,
                    )
                    edit = client.receive()["result"]
                    self.assertNotIn(
                        app.as_uri(),
                        [row["textDocument"]["uri"] for row in edit["documentChanges"]],
                    )
                    app.write_bytes((sample / "src/app.spx").read_bytes())
                finally:
                    client.close()

    def exercise(self, client, root, encoding):
        app, core, tests = [root / f"src/{x}.spx" for x in ("app", "core", "tests")]
        docs = {}
        serial = 0

        def ask(method, *, conflict=None, **params):
            nonlocal serial
            serial += 1
            client.send(method, params, serial)
            response = client.receive()
            self.assertEqual(response.get("id"), serial, response)
            if conflict is not None:
                kind, path, needle = conflict
                source, version = docs[path]
                name = params["newName"]
                start = source.index(needle) + needle.index(name.encode())
                span = Index(source, encoding).range(start, start + len(name.encode()))
                self.assertNotIn("result", response)
                error = response["error"]
                self.assertEqual(error["code"], -32803)
                self.assertIn(name, error["message"])
                self.assertIn("Choose another name", error["message"])
                self.assertEqual(
                    error["data"],
                    {
                        "kind": kind,
                        "textDocument": {"uri": path.as_uri(), "version": version},
                        "range": span,
                    },
                )
                return
            self.assertNotIn("error", response)
            return response["result"]

        def update(path, text, version):
            uri = path.as_uri()
            identifier = dict(uri=uri, version=version)
            if path not in docs:
                client.send(
                    "textDocument/didOpen",
                    dict(textDocument=dict(identifier, text=text.decode())),
                )
            else:
                client.send(
                    "textDocument/didChange",
                    dict(
                        textDocument=identifier,
                        contentChanges=[{"text": text.decode()}],
                    ),
                )
            packet = client.receive()
            self.assertEqual(packet["method"], "textDocument/publishDiagnostics")
            self.assertEqual(
                packet["params"], dict(uri=uri, version=version, diagnostics=[])
            )
            docs[path] = (text, version)

        def at(path, needle):
            source, version = docs[path]
            return dict(
                textDocument=dict(uri=path.as_uri(), version=version),
                position=Index(source, encoding).position(source.index(needle)),
            )

        def replay(edit):
            self.assertEqual(set(edit), {"documentChanges"})
            result = {}
            for change in edit["documentChanges"]:
                path = next(
                    p for p in docs if p.as_uri() == change["textDocument"]["uri"]
                )
                self.assertNotIn(path, result)
                source, version = docs[path]
                self.assertEqual(change["textDocument"]["version"], version)
                index = Index(source, encoding)
                limit = len(source)
                for row in reversed(change["edits"]):
                    span = row["range"]
                    a, b = index.offset(span["start"]), index.offset(span["end"])
                    self.assertTrue(0 <= a < b <= limit)
                    limit = a
                    source = source[:a] + row["newText"].encode() + source[b:]
                result[path] = source
            return result

        init = ask(
            "initialize",
            capabilities={
                "general": {"positionEncodings": [encoding]},
                "workspace": {"workspaceEdit": {"documentChanges": True}},
                "textDocument": {"rename": {"prepareSupport": True}},
            },
        )
        self.assertEqual(
            init["capabilities"]["renameProvider"], {"prepareProvider": True}
        )
        client.send("initialized", {})
        original = app.read_bytes()
        alias = original.replace(b"as add;", b"as plus;").replace(
            b"add(multiply", b"plus(multiply"
        )
        update(app, alias, 4)
        # A distinct alias can return all the way to disk even while the
        # declaration and the other importer are closed.
        prepared = ask(PREPARE, **at(app, b"plus("))
        self.assertEqual(prepared["placeholder"], "plus")
        self.assertEqual(
            replay(ask(RENAME, **at(app, b"plus;"), newName="add")), {app: original}
        )
        ask(
            RENAME,
            **at(app, b"plus("),
            newName="multiply",
            conflict=("import", app, b"as multiply;"),
        )
        self.assertIsNone(ask(PREPARE, **at(app, b"calculator.add")))
        provider = core.read_bytes().replace(b"left + right", b"left - right", 1)
        update(core, provider, 8)
        # tests.spx also imports add under its original spelling.
        self.assertIsNone(ask(PREPARE, **at(core, b"add(")))
        self.assertIsNone(ask(RENAME, **at(core, b"add("), newName="increase"))
        update(tests, tests.read_bytes(), 11)
        rename = ask(RENAME, **at(core, b"add("), newName="increase")
        revised_core = provider.replace(b"fn add(", b"fn increase(")
        revised_tests = (
            tests.read_bytes()
            .replace(b"as add;", b"as increase;")
            .replace(b"add(19", b"increase(19")
        )
        self.assertEqual(replay(rename), {core: revised_core, tests: revised_tests})
        ask(
            RENAME,
            **at(core, b"add("),
            newName="subtract",
            conflict=("declaration", core, b"fn subtract("),
        )
        # Restoring the same spelling in app makes all three files part of
        # the next edit. Applying it is exclusively the client's decision.
        update(app, original, 5)
        selected = at(app, b"add(multiply")
        self.assertEqual(ask(PREPARE, **selected)["placeholder"], "add")
        # Multiple import and declaration collisions. Target the first
        # declaration in the provider, even from a consumer call.
        ask(
            RENAME,
            **selected,
            newName="subtract",
            conflict=("declaration", core, b"fn subtract("),
        )
        result = ask(RENAME, **selected, newName="increase")
        self.assertEqual(ask(RENAME, **selected, newName="increase"), result)
        revised_app = original.replace(b"as add;", b"as increase;").replace(
            b"add(multiply", b"increase(multiply"
        )
        changed = replay(result)
        self.assertEqual(
            changed, {core: revised_core, app: revised_app, tests: revised_tests}
        )
        for path, text in changed.items():
            update(path, text, docs[path][1] + 1)
        self.assertIsNone(ask(RENAME, **selected, newName="stale"))
        (symbol,) = ask("workspace/symbol", query="calculator.add")
        self.assertEqual(symbol["name"], "increase")
        self.assertEqual(
            ask("textDocument/definition", **at(app, b"increase(multiply")),
            symbol["location"],
        )
        ask("shutdown")
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=10), 0)
