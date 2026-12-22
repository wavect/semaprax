"""Alternate local spellings must not hide an open project buffer."""

import unittest
from unittest.mock import patch

from positions import Index
from project import _decode
from session import Document
from test_project import A, B, MANIFEST, URIS, fixture, raw, setup_server


class ProjectAliases(unittest.TestCase):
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
        self.base = _decode(MANIFEST, 0, raw(fixture()))
        self.server.docs[URIS[1]] = Document(B, 7, None, 4)

    def test_aliases_refuse_project_navigation_and_rename(self):
        uri = URIS[0]
        aliases = (
            uri.replace("file:///", "file://localhost/", 1),
            uri.replace("file:///", "file:/", 1),
            uri.replace("a.spx", "%61.spx"),
            uri.replace("/a.spx", "/unused/../a.spx"),
            uri.replace("/a.spx", "/./a.spx"),
        )
        for alias in aliases:
            with self.subTest(alias=alias):
                self.server.docs[alias] = Document(A + b" ", 3, None)
                self.assertFalse(self.base.agrees(self.server.docs))
                with patch.object(self.server.project, "_disk", return_value=self.base):
                    for method in ("textDocument/definition", "textDocument/rename"):
                        params = {
                            "textDocument": {"uri": URIS[1], "version": 7},
                            "position": Index(B).position(B.index(b"plus(")),
                            "newName": "other",
                        }
                        response = self.server.dispatch(
                            {"id": 1, "method": method, "params": params}
                        )
                        self.assertIsNone(response["result"])
                del self.server.docs[alias]
                with patch.object(self.server.project, "_disk", return_value=self.base):
                    self.assertIs(self.server.project.read(self.server), self.base)
                    self.assertTrue(self.base.agrees(self.server.docs))

    def test_collision_refuses_even_when_both_spellings_are_open(self):
        self.server.docs[URIS[0]] = Document(A, 1, None)
        alias = URIS[0].replace("file:///", "file://localhost/", 1)
        self.server.docs[alias] = Document(A, 2, None)
        with patch.object(self.server.project, "_disk", return_value=self.base):
            self.assertIsNone(self.server.project.read(self.server))

    def test_unrelated_and_remote_uris_remain_opaque(self):
        self.server.docs["untitled:input.spx"] = Document(b"x", 1, None)
        remote = URIS[0].replace("file:///", "file://remote/", 1)
        self.server.docs[remote] = Document(b"x", 1, None)
        with patch.object(self.server.project, "_disk", return_value=self.base):
            self.assertIs(self.server.project.read(self.server), self.base)


if __name__ == "__main__":
    unittest.main()
