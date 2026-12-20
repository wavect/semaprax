"""Refuse incomplete, stale or invalid lists before accepting a measurement."""

from unittest import TestCase
from common import CheckedFailure, dumps, sha256
from edits_cost import decode, verify


class EditControls(TestCase):
    source = "aλbc".encode()
    canonical = "aλxb".encode()
    baseline = dict(source=sha256(source), canonical=sha256(canonical), helpers=1, scattered=True)

    def replay(self, **changes):
        row = dict(
            path="demo.spx",
            mode="lines",
            edits=[[3, 3, "x"], [4, 5, ""]],
            replacement_bytes=1,
            source_sha256=self.baseline["source"],
            canonical_sha256=self.baseline["canonical"],
        )
        row.update(changes)
        reply = dumps(
            dict(
                schema="semaprax.fmt-edits.v1",
                checked=1,
                canonical=False,
                max_edits=64,
                max_replacement_bytes=4096,
                changes=[row],
            )
        )
        verify(self.source, self.canonical, decode(reply, self.baseline))

    def test_exact_utf8(self):
        self.replay()
        with self.assertRaises(UnicodeDecodeError):
            self.replay(edits=[[2, 3, "x"]])

    def test_binding_order_limits_and_content(self):
        for changes in [
            dict(source_sha256=sha256(b"stale")),
            dict(canonical_sha256=sha256(b"wrong")),
            dict(edits=[[3, 4, "x"], [3, 5, ""]]),
            dict(edits=[[3, 3, "x"], [4, 6, ""]]),
            dict(edits=[[3, 3, "y"], [4, 5, ""]]),
            dict(edits=[[True, 3, "x"]]),
            dict(edits=[[0, 0, ""]] * 65, replacement_bytes=0),
            dict(edits=[[3, 3, "x" * 4097]], replacement_bytes=4097),
            dict(omitted="edit_budget_exceeded"),
            dict(replacement_bytes=2),
            dict(mode="range"),
        ]:
            with self.subTest(changes=changes), self.assertRaises(CheckedFailure):
                self.replay(**changes)
