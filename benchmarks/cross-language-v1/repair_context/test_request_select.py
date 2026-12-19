"""Tests for request_select.py against static fixtures and the pinned local tokenizers."""

from __future__ import annotations

import argparse
import json
import pathlib
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import request_select as rs  # noqa: E402
from common import CheckedFailure, TokenCounter  # noqa: E402

FAKE = [sys.executable, str(HERE / "fixtures" / "fake_semaprax.py")]
COUNTER = TokenCounter()


def tokenizers_available() -> bool:
    try:
        for name in rs.PINNED_TOKENIZERS:
            COUNTER.identity(name)
        return True
    except CheckedFailure:
        return False


REAL = unittest.skipUnless(tokenizers_available(), "pinned tiktoken assets are not cached locally")


class StubCounter:
    """Fixed counts for selection-rule tests; never used to claim measurements."""

    def __init__(self, counts: dict[bytes, int], failure: str | None = None) -> None:
        self.counts, self.failure, self.memo_hits = counts, failure, 0

    def identity(self, name: str) -> dict:
        if self.failure:
            raise CheckedFailure(self.failure, "stub")
        return {"name": name, "package_version": "stub", "vocabulary_fingerprint": "sha256:stub"}

    def count(self, data: bytes, name: str) -> int:
        return self.counts[data]


class ChooseRules(unittest.TestCase):
    def test_fallback_keeps_the_only_safe_fit(self) -> None:
        decision = rs.choose({"json": b"long", "model-text": b"x"}, StubCounter({}), "o200k_base", 1, 0)
        self.assertEqual(decision["selected"], "model-text")

    def test_tie_prefers_plain_json(self) -> None:
        decision = rs.choose({"json": b"a", "model-text": b"b"}, StubCounter({b"a": 5, b"b": 5}), "o200k_base", None, 100)
        self.assertEqual((decision["selected"], decision["reason"]), ("json", "tie_prefers_json"))

    def test_fewer_tokens_wins(self) -> None:
        decision = rs.choose({"json": b"a", "model-text": b"b"}, StubCounter({b"a": 9, b"b": 5}), "o200k_base", None, 100)
        self.assertEqual((decision["selected"], decision["reason"]), ("model-text", "fewest_tokens"))

    def test_limit_excludes_cheaper_only_when_it_does_not_fit(self) -> None:
        decision = rs.choose({"json": b"a", "model-text": b"b"}, StubCounter({b"a": 9, b"b": 5}), "o200k_base", 8, 100)
        self.assertEqual(decision["selected"], "model-text")
        decision = rs.choose({"json": b"a", "model-text": b"b"}, StubCounter({b"a": 5, b"b": 9}), "o200k_base", 8, 100)
        self.assertEqual((decision["selected"], decision["reason"]), ("json", "only_admitted_fit"))

    def test_refuses_when_nothing_fits(self) -> None:
        with self.assertRaises(CheckedFailure) as caught:
            rs.choose({"json": b"a", "model-text": b"b"}, StubCounter({b"a": 9, b"b": 9}), "o200k_base", 8, 100)
        self.assertEqual(caught.exception.reason, "request_too_large")

    def test_unknown_tokenizer_is_refused_not_fallen_back(self) -> None:
        with self.assertRaises(CheckedFailure) as caught:
            rs.choose({"json": b"a"}, StubCounter({}), "gpt2", None, 100)
        self.assertEqual(caught.exception.reason, "unknown_tokenizer")

    def test_unavailable_tokenizer_falls_back_to_json_with_reason(self) -> None:
        decision = rs.choose({"json": b"a", "model-text": b"b"}, StubCounter({}, "tokenizer_unavailable"), "o200k_base", None, 100)
        self.assertEqual((decision["selected"], decision["reason"]), ("json", "fallback_tokenizer_unavailable"))
        self.assertIsNone(decision["counts"]["json"]["request_tokens"])
        self.assertEqual(decision["admission_basis"], "utf8-bytes-upper-bound")

    def test_unavailable_scoring_refuses_when_byte_bound_exceeds_limit(self) -> None:
        with self.assertRaises(CheckedFailure) as caught:
            rs.choose({"json": b"abcdef"}, StubCounter({}, "tokenizer_unavailable"), "o200k_base", 3, 100)
        self.assertEqual(caught.exception.reason, "request_too_large")

    def test_scoring_byte_limit_falls_back(self) -> None:
        decision = rs.choose({"json": b"abcd", "model-text": b"ab"}, StubCounter({}), "o200k_base", None, 3)
        self.assertEqual((decision["selected"], decision["reason"]), ("json", "fallback_scoring_limit"))

    def test_no_admitted_encoding_is_refused(self) -> None:
        with self.assertRaises(CheckedFailure) as caught:
            rs.choose({}, StubCounter({}), "o200k_base", None, 100)
        self.assertEqual(caught.exception.reason, "no_admitted_encoding")


class PeerAndEnvelope(unittest.TestCase):
    def test_incompatible_peer_offers_admit_nothing(self) -> None:
        self.assertEqual(rs.admitted_encodings(["binary/1", "text/1", "model-text/3"]), ([], 3))
        self.assertEqual(rs.admitted_encodings(["model-text/2", "json"]), (["json", "model-text"], 0))

    def envelope(self, root: str = "app", length: str | None = None) -> bytes:
        data = root.encode()
        size = length if length is not None else str(len(data))
        return (rs.MODEL_TEXT_HEADER + b"profile 5 graph\nroot " + size.encode() + b" " + data
                + b"\nsource_revision 3 r-1\nsource_digest 3 d-1\ndict 0\nbody\n{}")

    def test_multibyte_metadata_uses_byte_lengths(self) -> None:
        self.assertEqual(rs.parse_model_text_metadata(self.envelope("東京"))["root"], "東京")

    def test_envelope_boundaries_fail_closed(self) -> None:
        for bad in (self.envelope("東京", "2"), self.envelope("app", "03"), self.envelope("app", "4"),
                    b"SEMAPRAX-COMPACT-TEXT 1\n", rs.MODEL_TEXT_HEADER + b"profile 5 graph\n"):
            with self.subTest(bad=bad[:40]), self.assertRaises(CheckedFailure):
                rs.parse_model_text_metadata(bad)


class FixtureCompiler(unittest.TestCase):
    def setUp(self) -> None:
        self.directory = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self.directory.name)

    def tearDown(self) -> None:
        self.directory.cleanup()

    def spec(self, selected: object, **extra: object) -> pathlib.Path:
        path = self.root / "input.json"
        path.write_text(json.dumps({"root": "app", "revision": "rev-1", "selected": selected, **extra}), encoding="utf-8")
        return path

    def args(self, path: pathlib.Path, **overrides: object) -> argparse.Namespace:
        values = dict(semaprax=None, profile="graph", input=path, selection=None, producer_option=None,
                      encoding="auto", tokenizer="o200k_base", frame="json-string", task_file=None,
                      peer_accepts="json,model-text/2", expected_revision=None, max_request_tokens=None,
                      scoring_max_bytes=rs.MAX_OUTPUT_BYTES, timeout=30.0, output=None)
        values.update(overrides)
        return argparse.Namespace(**values)

    @REAL
    def test_bounded_worker_agrees_with_pinned_counter(self) -> None:
        path = self.spec({"label": "東京", "value": "a" * 250})
        for tokenizer in sorted(rs.PINNED_TOKENIZERS):
            args = self.args(path, tokenizer=tokenizer)
            data, diagnostic = rs.select(args, argv=FAKE)
            expected, direct = rs.select(args, COUNTER, FAKE)
            self.assertEqual(data, expected)
            self.assertEqual(diagnostic["counts"], direct["counts"])
            self.assertEqual(diagnostic["tokenizer"], direct["tokenizer"])

    def test_excess_worker_memory_discards_all_scores(self) -> None:
        path = self.spec({"text": "é"})
        with patch("scoring._rss", return_value=2**31):
            _, diagnostic = rs.select(self.args(path), argv=FAKE)
            self.assertEqual(diagnostic["reason"], "fallback_scoring_budget")
            self.assertEqual(diagnostic["selected"], "json")
            self.assertTrue(all(c["request_tokens"] is None for c in diagnostic["counts"].values()))
            with self.assertRaises(CheckedFailure) as caught:
                rs.select(self.args(path, max_request_tokens=1), argv=FAKE)
            self.assertEqual(caught.exception.reason, "request_too_large")

    def test_explicit_encoding_cannot_bypass_request_limit(self) -> None:
        args = self.args(self.spec({}), encoding="json", max_request_tokens=1, scoring_max_bytes=0)
        with self.assertRaises(CheckedFailure) as caught:
            rs.select(args, argv=FAKE)
        self.assertEqual(caught.exception.reason, "request_too_large")

    def test_replayed_view_binds_profile_root_and_revision(self) -> None:
        view = rs.produce(FAKE, self.root, "graph", self.spec({"a": "naïve"}), None, [], 30.0, "rev-1")
        self.assertEqual((view.profile, view.root, view.source_revision), ("graph", "app", "rev-1"))
        self.assertEqual(json.loads(view.json), {"a": "naïve"})
        self.assertTrue(view.wire.endswith(view.json))

    def test_stale_expected_revision_is_refused(self) -> None:
        with self.assertRaises(CheckedFailure) as caught:
            rs.produce(FAKE, self.root, "graph", self.spec({}), None, [], 30.0, "rev-0")
        self.assertEqual(caught.exception.reason, "stale_revision")

    def test_revision_changing_during_selection_is_refused(self) -> None:
        with self.assertRaises(CheckedFailure) as caught:
            rs.produce(FAKE, self.root, "graph", self.spec({}, mutate=True), None, [], 30.0)
        self.assertIn(caught.exception.reason, {"stale_revision", "compiler_failed"})

    def test_selection_and_option_admission(self) -> None:
        path = self.spec({})
        for profile, selection, options in (("graph", "x", []), ("context", None, []), ("graph", None, [["--seed", "x"]])):
            with self.subTest(profile=profile), self.assertRaises(CheckedFailure):
                rs.produce(FAKE, self.root, profile, path, selection, options, 30.0)

    def test_explicit_encoding_is_preserved_without_scoring(self) -> None:
        path = self.spec({"k": "v"})
        request, diagnostics = rs.select(self.args(path, encoding="model-text"), StubCounter({}), FAKE)
        view = rs.produce(FAKE, self.root, "graph", path, None, [], 30.0)
        self.assertEqual(request, rs.frame_request("model-text", view, "json-string", ""))
        self.assertEqual(diagnostics["reason"], "explicit_encoding")

    def test_explicit_encoding_refused_by_incompatible_peer(self) -> None:
        with self.assertRaises(CheckedFailure) as caught:
            rs.select(self.args(self.spec({}), encoding="model-text", peer_accepts="json"), StubCounter({}), FAKE)
        self.assertEqual(caught.exception.reason, "peer_incompatible")

    def test_peer_without_model_text_gets_json(self) -> None:
        path = self.spec({"k": "v"})
        counter = StubCounter({})
        counter.count = lambda data, name: 1  # type: ignore[method-assign]
        request, diagnostics = rs.select(self.args(path, peer_accepts="json,binary/1"), counter, FAKE)
        self.assertEqual((diagnostics["selected"], diagnostics["reason"]), ("json", "only_admitted_encoding"))
        self.assertEqual(diagnostics["ignored_peer_offers"], 1)
        self.assertTrue(request.startswith(b'{"role":"user"'))

    def test_cost_diagnostics_carry_no_source_or_binding_values(self) -> None:
        path = self.spec({"secret": "do-not-record"})
        counter = StubCounter({})
        counter.count = lambda data, name: len(data)  # type: ignore[method-assign]
        _, diagnostics = rs.select(self.args(path), counter, FAKE)
        encoded = json.dumps(diagnostics)
        for value in ("do-not-record", "rev-1", str(self.root)):
            self.assertNotIn(value, encoded)

    @REAL
    def test_selected_request_is_never_costlier_on_both_tokenizers(self) -> None:
        repeated = {"items": [{"description": "a repeated long descriptive literal value", "id": index} for index in range(400)]}
        multilingual = {"text": "Grüße, 東京, مرحبا, \"quoted\" \\ back\nslash\ttab \u2028", "emoji": "🙂"}
        for name, selected in (("repeated", repeated), ("multilingual", multilingual), ("tiny", {})):
            path = self.spec(selected)
            for tokenizer in sorted(rs.PINNED_TOKENIZERS):
                for frame in ("json-string", "raw"):
                    with self.subTest(case=name, tokenizer=tokenizer, frame=frame):
                        request, diagnostics = rs.select(self.args(path, tokenizer=tokenizer, frame=frame), COUNTER, FAKE)
                        counts = {key: value["request_tokens"] for key, value in diagnostics["counts"].items()}
                        self.assertEqual(COUNTER.count(request, tokenizer), counts[diagnostics["selected"]])
                        self.assertEqual(counts[diagnostics["selected"]], min(counts.values()))
                        self.assertEqual(diagnostics["tokenizer"]["vocabulary_fingerprint"], rs.PINNED_TOKENIZERS[tokenizer])

    @REAL
    def test_escaping_is_counted_in_the_json_string_frame(self) -> None:
        view = rs.produce(FAKE, self.root, "graph", self.spec({"q": "\"x\" " * 50}), None, [], 30.0)
        raw = rs.frame_request("json", view, "raw", "")
        framed = rs.frame_request("json", view, "json-string", "")
        self.assertEqual(json.loads(framed)["content"].encode("utf-8"), raw)
        self.assertGreater(COUNTER.count(framed, "o200k_base"), COUNTER.count(raw, "o200k_base"))


if __name__ == "__main__":
    unittest.main()
