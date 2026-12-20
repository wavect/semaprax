"""Offline checks for matched repair input and refusal validation."""

import json
import unittest

import compare_matched as matched


def envelope(source, projection):
    return (
        json.dumps(
            {
                "schema": "semaprax.editor-buffer.v1",
                "operation": "suggest",
                "source_sha256": matched.m.sha(source),
                "projection": projection,
            }
        )
        + "\n"
    ).encode()


class MatchedRepair(unittest.TestCase):
    def test_binding_fixture_is_exact(self):
        source = matched.bindings(128)
        self.assertEqual(source.count(b": i32 = 1;"), 128)
        self.assertEqual(source.replace(b"1;", b"1i32;").count(b": i32 = 1i32;"), 128)

    def test_refusals_never_return_partial_edits(self):
        source = b"# x\n"
        projection = {
            "status": "rejected",
            "outcome": "limit",
            "edits": [],
            "rounds": 12,
        }
        self.assertIsNone(
            matched.verify_suggest(
                envelope(source, projection), source, b"// x\n", "limit", 1
            )
        )
        for mutation in (
            {"edits": [[0, 1, "//", "SPX-P001"]]},
            {"candidate_sha256": matched.m.sha(b"// x\n")},
            {"outcome": "unsupported"},
        ):
            with self.assertRaises(ValueError):
                matched.verify_suggest(
                    envelope(source, {**projection, **mutation}),
                    source,
                    b"// x\n",
                    "limit",
                    1,
                )

    def test_normalization_ignores_only_rounds(self):
        source = b"# x\n"
        projection = {
            "status": "rejected",
            "outcome": "limit",
            "edits": [],
            "rounds": 12,
        }
        first = matched.normalize_suggest(envelope(source, projection), source)
        second = matched.normalize_suggest(
            envelope(source, {**projection, "rounds": 1}), source
        )
        self.assertEqual(first, second)
        self.assertNotEqual(
            first,
            matched.normalize_suggest(
                envelope(source, {**projection, "outcome": "unsupported"}), source
            ),
        )
