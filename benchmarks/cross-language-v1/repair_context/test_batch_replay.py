"""Independent v1 framing, UTF-8 and closed-response checks."""

import json
from unittest import TestCase
from common import CheckedFailure
from batch_replay import SCHEMA, inventory, replay


class BatchControls(TestCase):
    def setUp(self):
        self.manifest = b"manifest"
        self.src = ["λa".encode(), b"keep", b"old"]
        self.dst = ["λb".encode(), b"keep", b""]
        self.doc = dict(
            schema=SCHEMA,
            checked=3,
            source_sha256=inventory(self.manifest, self.src),
            canonical_sha256=inventory(self.manifest, self.dst),
            changes=[[0, [[2, 3, "b"]]], [2, [[0, 3, ""]]]],
        )

    def wire(self, **changes):
        return json.dumps({**self.doc, **changes}).encode()

    def test_exact_or_stale(self):
        self.assertEqual(self.dst, replay(self.manifest, self.src, self.wire()))
        for manifest, sources in [
            (b"other", self.src),
            (self.manifest, [self.src[0], b"swap", b"old"]),
            (self.manifest, self.src[::-1]),
        ]:
            with self.assertRaises(CheckedFailure):
                replay(manifest, sources, self.wire())

    def test_reject_wire_and_edits(self):
        a, b = self.doc["changes"]
        for raw in [
            b"{}",
            self.wire(checked=True),
            self.wire(schema="other"),
            self.wire(omitted="edit_budget_exceeded"),
            self.wire().replace(b"{", b'{"checked":3,', 1),
            self.wire(canonical_sha256="wrong"),
            self.wire(changes=[b, a]),
            self.wire(changes=[a, a, b]),
            self.wire(changes=[a]),
            self.wire(changes=[[False, a[1]], b]),
            self.wire(changes=[[0, [[2, 3, "z"]]], b]),
            self.wire(changes=[[0, [[1, 1, ""], [2, 3, "b"]]], b]),
            self.wire(changes=[[0, [[0, 3, "λb"], [2, 3, ""]]], b]),
            self.wire(changes=[a, [2, [[0, 4, ""]]]]),
            self.wire(changes=[a, [2, [[0, 3, "x" * 4096]]]]),
            self.wire(changes=[[0, [[0, 0, ""]] * 63 + a[1]], b]),
        ]:
            with self.subTest(raw=raw[:90]), self.assertRaises(CheckedFailure):
                replay(self.manifest, self.src, raw)

    def test_total_insertion_budget_with_matching_digest(self):
        for size in (4096, 4097):
            dst = [b"x" * 2048, self.src[1], b"y" * (size - 2048)]
            raw = self.wire(
                canonical_sha256=inventory(self.manifest, dst),
                changes=[[i, [[0, len(self.src[i]), dst[i].decode()]]] for i in [0, 2]],
            )
            if size == 4096:
                self.assertEqual(dst, replay(self.manifest, self.src, raw))
            else:
                with self.assertRaises(CheckedFailure):
                    replay(self.manifest, self.src, raw)
