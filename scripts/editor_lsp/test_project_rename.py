"""Refuse stale, partial, substituted or unverified manifest edits."""

from copy import deepcopy
import unittest
from unittest.mock import Mock, patch

import module_rename
import modules
from positions import Index
from project import _decode
from projection import digest
from session import Document
from test_project import A, B, MANIFEST, URIS, fixture, raw, setup_server

PREPARE = "textDocument/prepareRename"
RENAME = "textDocument/rename"
EDITED = B.replace(b"plus", b"tally")


def extra_member(value):
    pad = b"module pad;\n//" + b"x" * (modules.MAX_SOURCE - 20) + b"\n"
    value["sources"].append(dict(path="z.spx", source=pad.decode(), sha256=digest(pad)))
    value["schema"] = "semaprax.editor-project.v2"
    return value


def checked_alias(*, wide=False):
    # Build the expected compiler receipt independently of the edit planner.
    # The import grows by one before main's ID. The call adds another byte.
    value = fixture()
    value["sources"][1].update(source=EDITED.decode(), sha256=digest(EDITED))
    value.update(project_revision=digest(A + EDITED), graph_digest=digest(b"next"))
    report = value["projection"]
    row = report["imports"][0]
    row.update(name="tally", end=row["end"] + 1)
    row = report["calls"][0]
    row.update(name="tally", start=row["start"] + 1, end=row["end"] + 2)
    for row in (report["functions"][1], report["identities"][2]):
        row["start"] += 1
        row["end"] += 1
    row = report["functions"][1]
    row["name_start"] += 1
    row["name_end"] += 1
    row["end"] += 1
    return _decode(
        MANIFEST,
        0,
        raw(extra_member(value) if wide else value),
        overlay=True,
        wide=wide,
    )


class ProjectRename(unittest.TestCase):
    def setUp(self):
        self.server = setup_server()
        self.server.initialize(
            {
                "capabilities": {
                    "workspace": {"workspaceEdit": {"documentChanges": True}}
                }
            }
        )
        self.server.dispatch({"method": "initialized", "params": {}})
        self.before = _decode(MANIFEST, 0, raw(fixture()))
        self.server.project.read = Mock(return_value=self.before)
        self.check = Mock(return_value=checked_alias())
        self.server.project.check_candidate = self.check
        self.doc = Document(B, 7, None, 4)
        self.doc.project = True
        self.server.docs[URIS[1]] = self.doc

    def request(self, method=RENAME, needle=b"plus(", new="tally", version=7):
        identifier = {"uri": URIS[1], "version": version}
        position = Index(B, self.server.encoding).position(B.index(needle))
        params = {"textDocument": identifier, "position": position}
        if method == RENAME:
            params["newName"] = new
        return self.server.dispatch({"id": 4, "method": method, "params": params})

    def test_opt_in_rechecks_disk_and_open_set_during_review(self):
        self.server.closed_file_rename = True
        self.server.project.authenticate_rename = Mock(return_value=True)
        self.assertIsNotNone(self.request()["result"])
        self.assertEqual(self.server.project.authenticate_rename.call_count, 2)
        self.server.project.authenticate_rename.reset_mock()
        self.server.project.authenticate_rename.side_effect = [True, False]
        self.assertIsNone(self.request()["result"])
        self.server.project.authenticate_rename.side_effect = None
        self.server.project.authenticate_rename.return_value = True

        def closed(server, before, expected):
            del server.docs[URIS[1]]
            return checked_alias()

        self.check.side_effect = closed
        self.assertIsNone(self.request()["result"])

    def test_closed_disk_drift_after_candidate_fails_closed(self):
        self.server.closed_file_rename = True
        self.server.project.authenticate_rename = Mock(side_effect=[True, False])
        self.assertIsNone(self.request()["result"])
        self.check.assert_called_once()

    def test_malformed_closed_rename_option_is_rejected(self):
        from session import Server

        for options in (
            {"semaprax": []},
            {"semaprax": {"closedFileRename": 1}},
            {"semaprax": {"closedFileRename": "true"}},
        ):
            with self.subTest(options=options):
                with self.assertRaises((ValueError, TypeError)):
                    Server(Mock()).initialize({"initializationOptions": options})

    def test_unrelated_initialization_options_remain_accepted(self):
        from session import Server

        for options in (
            [],
            "client-defined",
            7,
            {"other": {"enabled": True}},
            {"semaprax": {"unrelated": True}},
        ):
            with self.subTest(options=options):
                server = Server(Mock())
                server.initialize({"initializationOptions": options})
                self.assertFalse(server.closed_file_rename)

    def test_large_aggregate_requires_wide_project_but_each_file_remains_bounded(self):
        before = _decode(MANIFEST, 0, raw(extra_member(fixture())), wide=True)
        self.server.project.read.return_value = before
        self.check.return_value = checked_alias(wide=True)
        self.assertIsNone(self.request()["result"])
        self.check.assert_not_called()
        self.server.project.wide = True
        result = self.request()["result"]
        self.assertEqual(len(result["documentChanges"]), 1)
        self.assertEqual(len(result["documentChanges"][0]["edits"]), 2)
        self.check.assert_called_once()
        data = b"x" * modules.MAX_SOURCE
        with self.assertRaisesRegex(ValueError, "member limit"):
            module_rename._candidate([data], {}, [(0, 0, 1, "xx")], wide_project=True)
        with self.assertRaisesRegex(ValueError, "candidate limit"):
            module_rename._candidate([data] * 9, {}, [], wide_project=True)

    def test_only_local_alias_edits_with_utf16_and_utf8_offsets(self):
        for encoding in ("utf-16", "utf-8"):
            with self.subTest(encoding=encoding):
                self.server.encoding = encoding
                self.check.reset_mock()
                index = Index(B, encoding)
                spans = [
                    index.range(i, i + 4)
                    for i in [B.index(b"plus;"), B.index(b"plus(")]
                ]
                self.assertEqual(
                    self.request(PREPARE)["result"],
                    {"range": spans[1], "placeholder": "plus"},
                )
                self.check.assert_not_called()
                result = self.request(needle=b"plus;")["result"]
                self.assertEqual(
                    result,
                    {
                        "documentChanges": [
                            {
                                "textDocument": {"uri": URIS[1], "version": 7},
                                "edits": [
                                    {"range": span, "newText": "tally"}
                                    for span in spans
                                ],
                            }
                        ]
                    },
                )
                self.check.assert_called_once_with(
                    self.server, self.before, {URIS[0]: A, URIS[1]: EDITED}
                )
                self.assertEqual(self.doc.source, B)

    def test_versioned_support_reserved_literals_and_unchecked_names(self):
        for needle in (b'"calc.add"', b"calc.add", b"main(", b"42"):
            self.assertIsNone(self.request(PREPARE, needle)["result"])
            self.assertIsNone(self.request(RENAME, needle)["result"])
        for new in (
            "plus",
            "main",
            "fn",
            "two words",
            "a.b",
            "x" * 129,
            "",
            None,
            False,
        ):
            self.assertIsNone(self.request(new=new)["result"])
        self.assertIsNone(self.request(version=6)["result"])
        self.doc.block()
        self.assertIsNone(self.request()["result"])
        self.server.fixes = False
        self.assertEqual(self.request()["error"]["code"], -32601)
        self.check.assert_not_called()

    def test_rejected_missing_or_changed_candidate_has_no_partial_edits(self):
        for key, value in [
            ("base_revision", digest(b"wrong")),
            ("status", "rejected"),
            ("identities", []),
            ("sources", dict(self.before.sources)),
            ("projection", self.before.projection),
        ]:
            with self.subTest(key=key):
                after = checked_alias()
                setattr(after, key, value)
                self.check.return_value = after
                self.assertIsNone(self.request()["result"])
        self.check.return_value = None
        self.assertIsNone(self.request()["result"])
        self.check.side_effect = OSError("interrupted")
        self.assertIsNone(self.request()["result"])

    def test_resealed_wrong_calls_and_stale_identity_positions_fail(self):
        after = checked_alias()
        other = deepcopy(dict(after.projection))
        other["calls"][0]["target"] = "app.😀"
        after.projection = modules.Projection(other, list(after.sources.values()))
        self.check.return_value = after
        self.assertIsNone(self.request()["result"])
        for key, value in [
            ("start", True),
            ("end", 2),
            ("kind", "import_id"),
            ("target", "calc.add"),
        ]:
            after = checked_alias()
            after.identities[-1][key] = value
            self.check.return_value = after
            self.assertIsNone(self.request()["result"])

    def test_versioned_conflict_points_to_name_and_requires_a_current_snapshot(self):
        value = fixture()
        source = B + '@id("taken.😀") fn tally() -> i64 { 1 }\r\n'.encode()
        value["sources"][1].update(source=source.decode(), sha256=digest(source))
        start = source.index(b"fn tally")
        ident = source.index(b'"taken.')
        value["projection"]["functions"].append(
            dict(
                doc=1,
                id="taken.😀",
                name="tally",
                start=start,
                end=source.index(b"}", start) + 1,
                name_start=start + 3,
                name_end=start + 8,
            )
        )
        value["projection"]["identities"].append(
            dict(
                doc=1,
                kind="declaration_id",
                target="taken.😀",
                start=ident,
                end=source.index(b'"', ident + 1) + 1,
            )
        )
        self.server.project.read.return_value = _decode(MANIFEST, 0, raw(value))
        self.doc.source = source
        for encoding in ("utf-16", "utf-8"):
            self.server.encoding = encoding
            result = self.request()
            self.assertNotIn("result", result)
            self.assertEqual(result["error"]["code"], -32803)
            self.assertEqual(
                result["error"]["data"],
                {
                    "kind": "declaration",
                    "textDocument": {"uri": URIS[1], "version": 7},
                    "range": Index(source, encoding).range(start + 3, start + 8),
                },
            )
        self.assertIsNone(self.request(version=6)["result"])
        planner = module_rename._plan

        def drift(*args):
            self.doc.epoch += 1
            return planner(*args)

        with patch.object(module_rename, "_plan", side_effect=drift):
            self.assertIsNone(self.request()["result"])
        self.doc.source = B
        self.assertIsNone(self.request()["result"])
        self.check.assert_not_called()

    def test_changes_during_review_cannot_escape(self):
        def changed(server, before, expected):
            self.doc.epoch += 1
            return checked_alias()

        self.check.side_effect = changed
        self.assertIsNone(self.request()["result"])
        self.check.assert_called_once()
        self.server.project.read.return_value = None
        self.assertIsNone(self.request(PREPARE)["result"])
