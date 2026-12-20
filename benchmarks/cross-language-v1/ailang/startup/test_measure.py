"""Reject malformed startup evidence and response drift."""

import importlib.util
from pathlib import Path
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "startup_measure", Path(__file__).with_name("measure.py")
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class Controls(unittest.TestCase):
    def test_exact_source_footer_and_verdict(self):
        source = b"source"
        request = m.m.wire([source.decode()])
        revision = m.m.sha(b"revision")
        footer = dict(status="verified", path="probe.spx", revision=revision)
        item = dict(index=0, source=m.m.sha(source), rows=[footer], exit=0)
        full = m.m.wire(dict(schema="semaprax.check-batch.v1", items=[item])) + b"\n"
        verdict = (
            m.m.wire(
                dict(
                    schema="semaprax.check-verdict.v1",
                    request=m.m.sha(request),
                    items=[[0]],
                )
            )
            + b"\n"
        )
        self.assertEqual(m.validate(full, verdict, source, request), revision)
        for changed in [
            full.replace(b'"index":0', b'"index":1'),
            full.replace(b'"exit":0', b'"exit":false'),
            full.replace(b"probe.spx", b"wrong.spx"),
            full.replace(revision.encode(), b"sha256:BAD"),
            full.replace(m.m.sha(source).encode(), m.m.sha(b"other").encode()),
            full.rstrip(b"\n"),
            full + full,
        ]:
            with self.assertRaises(ValueError):
                m.validate(changed, verdict, source, request)
        for changed in [
            verdict.replace(m.m.sha(request).encode(), m.m.sha(b"other").encode()),
            verdict.replace(b"[[0]]", b"[[1]]"),
        ]:
            with self.assertRaises(ValueError):
                m.validate(full, changed, source, request)

    def test_empty_profiles_are_refused(self):
        with (
            patch.object(m, "PROFILES", {}),
            patch.object(m.m.ladder, "file_sha", return_value="pin"),
            patch.object(Path, "is_dir", return_value=True),
        ):
            with self.assertRaises(ValueError):
                m.run(Path("/old"), Path("/new"), Path("/tmp"))
