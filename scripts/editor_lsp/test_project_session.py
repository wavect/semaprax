"""Project polling, speculative authority and bounded transport lifetime."""

import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from project import Project, _decode
from project_session import ProjectSession
from test_project import A, B, MANIFEST, URIS, fixture, raw, setup_server, unchanged


class ProjectChecks(unittest.TestCase):
    def test_prepared_session_is_idle_until_first_request_and_closed(self):
        from types import SimpleNamespace

        worker = SimpleNamespace(
            compiler=Path("/trusted/compiler"), scratch=Path("/tmp")
        )
        prepared = object()
        with patch("project_session.ProjectSession") as session:
            project = Project(
                MANIFEST,
                resident=True,
                wide=True,
                contracts=True,
                prepared=prepared,
                worker=worker,
            )
            session.assert_called_once_with(
                worker.compiler, worker.scratch, Path(MANIFEST), True, contracts=True
            )
            session.return_value.start.assert_called_once_with(prepared)
            session.return_value.request.assert_not_called()
            project.close()
            session.return_value.abort.assert_called_once()

    def test_profile_is_explicit(self):
        for wide in (False, True):
            other = dict(
                fixture(),
                schema="semaprax.editor-project.v1"
                if wide
                else "semaprax.editor-project.v2",
            )
            with self.assertRaises(ValueError):
                _decode(MANIFEST, 0, raw(other), wide=wide)
            padded = A + b" " * (256 << 10)
            other["schema"] = (
                "semaprax.editor-project.v2" if wide else "semaprax.editor-project.v1"
            )
            other["sources"] = fixture((padded, B))["sources"]
            with self.assertRaises(ValueError):
                _decode(MANIFEST, 0, raw(other), wide=wide)

    @patch.object(Project, "_invoke")
    def test_speculation_reauthenticates_and_never_installs(self, invoke):
        server = setup_server()
        project = server.project
        invoke.side_effect = [
            (0, raw(x))
            for x in (fixture(), unchanged(), unchanged(), fixture(), fixture())
        ]
        before = project.read(server)
        self.assertIs(
            project.check_candidate(server, before, dict(before.sources)), before
        )
        self.assertEqual(invoke.call_count, 2)
        changed = {URIS[0]: A, URIS[1]: B.replace(b"42", b"43")}
        self.assertIsNone(project.check_candidate(server, before, changed))
        self.assertIsNone(project._base)
        self.assertIsNone(project._last)
        after = project.read(server)
        self.assertIsNot(before, after)
        self.assertIsNone(project.check_candidate(server, before, before.sources))
        self.assertEqual(invoke.call_count, 5)

    @patch("project_session.ProjectSession.request")
    def test_broken_stream_reaped_and_drift_never_retried_on_edit(self, request):
        from project_session import Drift

        server = setup_server()
        project = server.project
        project.resident = True
        request.side_effect = [(0, raw(fixture())), Drift(), OSError(), (0, b"{}\n")]
        snapshot = project.read(server)
        child = project._session
        self.assertIsNone(project.check_candidate(server, snapshot, snapshot.sources))
        self.assertEqual(request.call_count, 2)
        self.assertTrue(child.closed)
        for _ in range(2):
            self.assertIsNone(project.read(server))
            self.assertIsNone(project._session)

    @unittest.skipUnless(os.environ.get("SPX"), "SPX required")
    def test_real_rotation_and_reap(self):
        manifest = (
            Path(__file__).resolve().parents[2]
            / "examples/calculator-project/semaprax.toml"
        )
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as scratch:
            session = ProjectSession(os.environ["SPX"], scratch, manifest, False)
            try:
                first = session.request(b'{"op":"base"}')
                self.assertEqual(first[0], 0)
                for _ in range(63):
                    self.assertEqual(first, session.request(b'{"op":"base"}'))
                for attr, bound in (
                    ("frames", 64),
                    ("sent", 8 << 20),
                    ("received", 16 << 20),
                ):
                    old = session.proc
                    if attr == "frames":
                        self.assertEqual(session.frames, bound)
                    else:
                        setattr(session, attr, bound)
                    self.assertEqual(session.request(b'{"op":"base"}'), first)
                    self.assertEqual(old.poll(), 0)
                    self.assertEqual(session.frames, 1)
                last = session.proc
                with self.assertRaises(ValueError):
                    session.request(b"x" * (1 << 20))
            finally:
                session.abort()
            self.assertIsNotNone(last.poll())
