"""Authenticated editor project boundary, independent of the installed compiler."""

from copy import deepcopy
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import modules
from positions import Index
import project
from projection import digest
from session import Document, Server
from wire import compact, decode

FILE = Path(__file__).resolve()
ROOT = FILE.parent / "host #1"
MANIFEST = ROOT / "semaprax.toml"
A = b'module a;\r\n@id("calc.add") fn add(x: i64) -> i64 { x }\r\n'
B = (
    'module b;\r\nuse function @id("calc.add") from a as plus;\r\n'
    '@id("app.😀") fn main() -> i64 { plus(42) }\r\n'
).encode()
URIS = [(ROOT / path).as_uri() for path in ("a.spx", "b.spx")]
REV = digest(A + B)


def fixture(sources=(A, B)):
    rows = []
    data = {"functions": [], "imports": [], "calls": [], "identities": []}
    for d, source in enumerate(sources):
        ident, name = [("calc.add", "add"), ("app.😀", "main")][d]
        rows.append(
            dict(
                path=("a.spx", "b.spx")[d],
                source=source.decode(),
                sha256=digest(source),
            )
        )
        start = source.index(b"fn ")
        data["functions"].append(
            dict(
                doc=d,
                id=ident,
                name=name,
                start=start,
                end=source.index(b"}", start) + 1,
                name_start=start + 3,
                name_end=start + 3 + len(name),
            )
        )
        if d:
            alias = source.index(b"plus;")
            call = source.index(b"plus(")
            data["imports"].append(
                dict(doc=d, target="calc.add", name="plus", start=alias, end=alias + 4)
            )
            data["calls"].append(
                dict(
                    doc=d,
                    target="calc.add",
                    caller=ident,
                    name="plus",
                    start=call,
                    end=call + 4,
                )
            )
            pos = source.index(b'"calc.add"')
            data["identities"].append(
                dict(
                    doc=d, kind="import_id", target="calc.add", start=pos, end=pos + 10
                )
            )
        pos = source.rindex(b"@id(") + 4
        data["identities"].append(
            dict(
                doc=d,
                kind="declaration_id",
                target=ident,
                start=pos,
                end=source.index(b'"', pos + 1) + 1,
            )
        )
    return dict(
        schema="semaprax.editor-project.v1",
        status="verified",
        base_revision=REV,
        project_revision=REV,
        graph_digest=digest(b"graph"),
        sources=rows,
        projection=data,
        diagnostics=[],
    )


def raw(report):
    return compact(report) + b"\n"


def unchanged():
    return dict(fixture(), status="unchanged", sources=[], projection=None)


def setup_server():
    return Server(SimpleNamespace(compiler=FILE, scratch=FILE.parent), project=MANIFEST)


class ProjectTests(unittest.TestCase):
    def test_registration_is_host_only(self):
        independent = Server(SimpleNamespace())
        independent.initialize(
            {
                "rootUri": ROOT.as_uri(),
                "initializationOptions": {"project": str(MANIFEST)},
            }
        )
        self.assertIsNone(independent.project)
        server = setup_server()
        with self.assertRaises(ValueError):
            server.initialize({"initializationOptions": {"semapraxModules": URIS}})
        caps = server.initialize(
            {"capabilities": {"textDocument": {"diagnostic": {}}}}
        )["capabilities"]
        self.assertTrue(caps["diagnosticProvider"]["interFileDependencies"])

    def test_closed_search_references_and_literal_selection(self):
        snapshot = project._decode(MANIFEST, 0, raw(fixture()))
        self.assertTrue(snapshot.agrees({}))
        self.assertIn("host%20%231", URIS[0])
        for encoding in ("utf-8", "utf-16"):
            index = Index(B, encoding)
            loc = {
                "uri": URIS[0],
                "range": Index(A, encoding).range(
                    A.index(b"add("), A.index(b"add(") + 3
                ),
            }
            self.assertEqual(
                snapshot.search("CALC.", encoding),
                [
                    {
                        "name": "add",
                        "kind": 12,
                        "containerName": "calc.add",
                        "location": loc,
                    }
                ],
            )
            for start in [B.index(b'"calc.add"'), B.index(b"plus;"), B.index(b"plus(")]:
                params = {"position": index.position(start + 1)}
                self.assertEqual(
                    snapshot.answer(
                        {}, encoding, URIS[1], "textDocument/definition", params
                    ),
                    loc,
                )
                for include, count in [(False, 1), (True, 3)]:
                    params["context"] = {"includeDeclaration": include}
                    rows = snapshot.answer(
                        {}, encoding, URIS[1], "textDocument/references", params
                    )
                    self.assertEqual(len(rows), count)
                    self.assertEqual(
                        rows[-1],
                        {
                            "uri": URIS[1],
                            "range": index.range(
                                B.index(b"plus("), B.index(b"plus(") + 4
                            ),
                        },
                    )
            self.assertIsNone(
                snapshot.select(
                    URIS[1], encoding, index.position(B.index(b"plus(") + 4)
                )
            )

    def test_single_file_manifest_does_not_expand_module_group_contract(self):
        report = fixture((A,))
        with self.assertRaises(ValueError):
            modules.validate([A], b"", {})
        self.assertEqual(
            list(project._decode(MANIFEST, 0, raw(report)).declarations), ["calc.add"]
        )
        escaped = A.replace(b"calc.add", rb"calc.\u{61}dd")
        found = project._decode(MANIFEST, 0, raw(fixture((escaped,))))
        self.assertEqual(found.identities[0]["target"], "calc.add")

    def test_reject_unsafe_paths_stale_digests_malformations_and_crossed_tokens(self):
        def bad(report):
            with self.assertRaises((ValueError, TypeError)):
                project._decode(MANIFEST, 0, raw(report))

        for path in [
            "/outside.spx",
            "../out.spx",
            "a/../x.spx",
            "a//b.spx",
            "./a.spx",
            "b.spx",
            r"a\b.spx",
            "a.spx\x00.spx",
            "file:x.spx",
        ]:
            report = fixture()
            report["sources"][0]["path"] = path
            bad(report)
        for changes in [
            {"status": "unknown"},
            {"graph_digest": None},
            {"base_revision": digest(b"stale")},
            {"sources": []},
            {"unexpected": True},
            {"projection": None},
        ]:
            bad(dict(fixture(), **changes))
        report = fixture()
        report["sources"][0]["sha256"] = digest(b"other")
        bad(report)
        for key, update in [
            ("calls", {"caller": "calc.add"}),
            ("calls", {"start": True}),
            ("imports", {"name": "elsewhere"}),
            ("identities", {"target": "wrong"}),
            ("identities", {"doc": 1}),
            ("identities", {"kind": "import_id"}),
            ("identities", {"start": A.index(b'"calc.add"') + 1}),
            ("identities", {"end": len(A)}),
            ("identities", {"uri": "file:///x"}),
        ]:
            report = fixture()
            report["projection"][key][0].update(update)
            bad(report)
        report = fixture()
        report["projection"]["identities"].reverse()
        bad(report)
        report["projection"]["identities"].pop()
        bad(report)
        for wire in [
            raw(fixture())[:-1],
            raw(fixture()) * 2,
            b'{"status":"verified",' + raw(fixture())[1:],
            b" " * (1 << 20) + raw(fixture()),
        ]:
            with self.assertRaises(ValueError):
                project._decode(MANIFEST, 0, wire)

    @patch.object(project._resident, "invoke")
    def test_reauthenticate_overlay_cache_exact_bytes_and_no_fallback(self, invoke):
        server = setup_server()
        modified = B.replace(b"42", b"43")
        server.docs[URIS[1]] = Document(modified, 3, None)
        server.docs["file:///nonmember.spx"] = Document(b"unrelated", 1, None)
        overlay = dict(fixture((A, modified)), project_revision=digest(A + modified))
        invoke.side_effect = [
            (0, raw(v))
            for v in [fixture(), overlay, unchanged(), unchanged(), fixture()]
        ]
        result = server.project.read(server)
        self.assertTrue(result.agrees(server.docs))
        self.assertTrue(result is server.project.read(server))
        self.assertEqual(invoke.call_count, 3)
        self.assertEqual(
            invoke.call_args_list[2].args[0][-3:], ["--if-revision", REV, "--json"]
        )
        args, data, _, _ = invoke.call_args_list[1].args
        self.assertEqual(
            args[1:],
            ["check", str(MANIFEST), "--editor-project", "--overlay", "--json"],
        )
        self.assertEqual(
            decode(data),
            {
                "schema": "semaprax.project-overlay.v1",
                "base_revision": REV,
                "overlays": [{"path": "b.spx", "source": modified.decode()}],
            },
        )
        server.docs[URIS[1]].source = modified.replace(b"43", b"44")
        # A compiler reply for the previous bytes or base is never a fallback.
        self.assertIsNone(server.project.read(server))
        invoke.side_effect = [(0, raw(unchanged())), (1, b""), OSError("failure")]
        for _ in range(3):
            self.assertIsNone(server.project.read(server))

    def test_repeated_diagnostics_share_only_the_matching_snapshot_index(self):
        import project_reports

        rejected = dict(
            fixture(),
            status="rejected",
            projection=None,
            project_revision=None,
            graph_digest=None,
            diagnostics=[
                dict(doc=1, code="SPX-P001", message=f"problem {i}", start=0, end=i)
                for i in range(1, 5)
            ],
        )
        snapshot = project._decode(MANIFEST, 1, raw(rejected), overlay=True)
        with patch.object(project, "Index", wraps=Index) as build:
            for encoding in ("utf-16", "utf-16", "utf-8"):
                reports = project_reports._reports(snapshot, URIS, {}, encoding)
                rows = reports[URIS[1]]
                self.assertEqual(
                    [r["message"] for r in rows], [f"problem {i}" for i in range(1, 5)]
                )
                self.assertEqual(
                    [r["range"]["end"]["character"] for r in rows], [1, 2, 3, 4]
                )
            self.assertEqual(build.call_count, 2)
            other = project._decode(MANIFEST, 1, raw(rejected), overlay=True)
            project_reports._reports(other, URIS, {}, "utf-16")
            self.assertEqual(build.call_count, 3)

    @patch.object(project._resident, "invoke")
    def test_rejected_overlay_keeps_locations_and_has_no_graph(self, invoke):
        server = setup_server()
        rejected = dict(
            fixture(),
            status="rejected",
            projection=None,
            project_revision=None,
            graph_digest=None,
            diagnostics=[
                dict(doc=1, code="SPX-P001", message="missing token", start=0, end=1)
            ],
        )
        rejected["sources"][1].update(source="bad", sha256=digest(b"bad"))
        server.docs[URIS[1]] = Document(b"bad", 2, None)
        wrong = deepcopy(rejected)
        wrong["diagnostics"][0]["end"] = 4
        invoke.side_effect = [
            (0, raw(fixture())),
            (1, raw(rejected)),
            (0, raw(fixture())),
            (1, raw(wrong)),
        ]
        snapshot = server.project.read(server)
        self.assertEqual(snapshot.status, "rejected")
        self.assertTrue(snapshot.agrees(server.docs))
        self.assertFalse(snapshot.sites)
        self.assertFalse(snapshot.declarations)
        self.assertIsNone(server.project.read(server))
