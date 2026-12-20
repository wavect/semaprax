"""Tests for example_help.py against a static fixture compiler and the committed catalog."""

from __future__ import annotations

import argparse
import json
import pathlib
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import example_help as eh  # noqa: E402
from common import CheckedFailure, TokenCounter  # noqa: E402

FAKE = [sys.executable, str(HERE / "fixtures" / "fake_semaprax.py")]
COUNTER = TokenCounter()


def tokenizers_available() -> bool:
    try:
        for name in eh.PINNED_TOKENIZERS:
            COUNTER.identity(name)
        return True
    except CheckedFailure:
        return False


def entry(identifier: str, code: str | None, before: str, after: str, **extra: object) -> dict:
    return {"id": identifier, "class": "fixture", "domain": "types", "stage": "check", "expected_code": code,
            "profile": "source", "targets": ["interpreter"], "facts": {}, "origin": "fixture",
            "why": "fixture", "before": before, "after": after, "after_run_exit": 0, **extra}


FIXTURE_ENTRIES = [
    entry("usize-a", "SPX-T208", "// BAD:SPX-T208\nlet a\n", "let a\n", facts={"operand_types": "usize,i64"}),
    entry("usize-b", "SPX-T208", "// BAD:SPX-T208\nlet b\n", "let b\n", facts={"operand_types": "u8,i64"}),
    entry("loan", "SPX-H006", "// BAD:SPX-H006\n", "ok\n"),
    entry("wrong-code", "SPX-U101", "// BAD:SPX-T999\n", "ok\n"),
    entry("bad-fix", "SPX-P106", "// BAD:SPX-P106\n", "// BAD:SPX-P106 still\n"),
    entry("drops-law", "SPX-P107", "// BAD:SPX-P107\n    requires x > 0\n", "ok\n"),
    entry("widens", "SPX-P108", "// BAD:SPX-P108\n", "permit { fs.read }\n"),
    entry("law-pinned", "SPX-R001", "    requires v > 0\n// PANIC:SPX-R001\n", "    requires v > 0\n", stage="run"),
    entry("law-unpinned", None, "// PANIC:SPX-R002\n", "ok\n", stage="run"),
    entry("project", "SPX-G170", "// BAD:SPX-G170\n", "ok\n", profile="calculator-v1"),
]


class Qualification(unittest.TestCase):
    def setUp(self) -> None:
        self.directory = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self.directory.name)
        self.catalog = self.root / "catalog.json"
        self.catalog.write_text(json.dumps({"schema": eh.CATALOG_SCHEMA, "entries": FIXTURE_ENTRIES}), encoding="utf-8")
        record = eh.qualify(argparse.Namespace(catalog=self.catalog, timeout=30.0), argv=FAKE)
        self.qualification = self.root / "qualification.json"
        self.qualification.write_text(json.dumps(record), encoding="utf-8")
        self.statuses = {item["id"]: item for item in record["entries"]}

    def tearDown(self) -> None:
        self.directory.cleanup()

    def select(self, source_text: str, **overrides: object) -> dict:
        source = self.root / "work.spx"
        source.write_text(source_text, encoding="utf-8")
        values = dict(catalog=self.catalog, qualification=self.qualification, source=source, stage="check",
                      profile="source", target="interpreter", fact=None, seen_help_id=None, seen_revision=None,
                      budget=10_000, timeout=30.0)
        values.update(overrides)
        return eh.select(argparse.Namespace(**values), argv=FAKE, counter=COUNTER)

    def test_statuses_follow_compiler_observations(self) -> None:
        expected = {"usize-a": "qualified", "usize-b": "qualified", "loan": "qualified", "wrong-code": "not_reproduced",
                    "bad-fix": "fix_rejected", "drops-law": "fix_drops_law", "widens": "fix_widens_authority",
                    "law-pinned": "qualified", "law-unpinned": "needs_pinning", "project": "profile_unsupported_by_adapter"}
        self.assertEqual({key: value["status"] for key, value in self.statuses.items()}, expected)
        self.assertEqual(self.statuses["wrong-code"]["observed_code"], "SPX-T999")
        self.assertEqual(self.statuses["law-unpinned"]["observed_code"], "SPX-R002")
        self.assertEqual(self.statuses["loan"]["help_command"], "semaprax help diagnostic SPX-H006")

    def test_one_example_keeps_the_diagnostic_verbatim(self) -> None:
        response = self.select("// BAD:SPX-H006\n")
        self.assertEqual(response["outcome"], "example")
        self.assertEqual(response["example"]["id"], "loan")
        self.assertEqual(response["diagnostic"]["location"], {"line": 1, "column": 1, "start": 0, "end": 1})
        self.assertEqual(response["diagnostic"]["help"], "fixture help")
        self.assertTrue(response["help_id"].startswith("spx-help:"))

    def test_forged_help_command_does_not_survive_replay(self) -> None:
        record = json.loads(self.qualification.read_text())
        next(r for r in record["entries"] if r["id"] == "loan")["help_command"] = "forged"
        self.qualification.write_text(json.dumps(record))
        response = self.select("// BAD:SPX-H006\n")
        self.assertEqual(response["reason"], "qualification_drift")
        self.assertNotIn("example", response)

    def test_repeated_example_suppressed_only_within_the_same_revision(self) -> None:
        first = self.select("// BAD:SPX-H006\n")
        again = self.select("// BAD:SPX-H006\n", seen_help_id=first["help_id"], seen_revision=first["source_revision"])
        self.assertEqual(again["example_omitted"], "unchanged_within_revision")
        self.assertNotIn("example", again)
        self.assertEqual(again["diagnostic"]["code"], "SPX-H006")
        edited = self.select("// BAD:SPX-H006\nedited\n", seen_help_id=first["help_id"], seen_revision=first["source_revision"])
        self.assertIn("example", edited)

    def test_ambiguity_returns_bounded_questions_and_facts_resolve_it(self) -> None:
        response = self.select("// BAD:SPX-T208\n")
        self.assertEqual(response["outcome"], "ambiguous")
        self.assertEqual(response["questions"], [{"fact": "operand_types", "choices": ["u8,i64", "usize,i64"]}])
        self.assertNotIn("example", response)
        resolved = self.select("// BAD:SPX-T208\n", fact=["operand_types=u8,i64"])
        self.assertEqual(resolved["example"]["id"], "usize-b")

    def test_negative_controls_return_routes_without_examples(self) -> None:
        for source, overrides in (("// BAD:SPX-T999\n", {}), ("// BAD:SPX-H006\n", {"profile": "calculator-v1"}),
                                  ("// BAD:SPX-H006\n", {"target": "native"}),
                                  ("// BAD:SPX-T208\n", {"fact": ["operand_types=f64"]})):
            with self.subTest(source=source, overrides=overrides):
                response = self.select(source, **overrides)
                self.assertEqual(response["outcome"], "no_compatible_example")
                self.assertNotIn("example", response)
                self.assertIn("semaprax help diagnostic", response["routes"][0])

    def test_clean_source_and_run_stage_law(self) -> None:
        self.assertEqual(self.select("fine\n")["outcome"], "no_failure")
        response = self.select("// PANIC:SPX-R001\n", stage="run")
        self.assertEqual(response["example"]["id"], "law-pinned")
        self.assertIn("requires v > 0", response["example"]["after"])

    def test_stale_catalog_or_compiler_returns_route_only(self) -> None:
        record = json.loads(self.qualification.read_text(encoding="utf-8"))
        record["compiler"]["executable_sha256"] = "sha256:other"
        self.qualification.write_text(json.dumps(record), encoding="utf-8")
        self.assertEqual(self.select("// BAD:SPX-H006\n")["reason"], "compiler_changed_since_qualification")
        self.catalog.write_text(self.catalog.read_text(encoding="utf-8") + " ", encoding="utf-8")
        self.assertEqual(self.select("// BAD:SPX-H006\n")["reason"], "stale_qualification")

    def test_over_budget_example_is_omitted_with_reason(self) -> None:
        response = self.select("// BAD:SPX-H006\n", budget=3)
        self.assertIn(response["example_omitted"], {"over_budget", "tokenizer_unavailable_over_byte_bound"})
        self.assertEqual(response["diagnostic"]["code"], "SPX-H006")


class CommittedCatalog(unittest.TestCase):
    def test_static_shape_laws_and_authority(self) -> None:
        _, entries = eh.load_catalog(HERE / "examples.json")
        self.assertEqual({item["class"] for item in entries},
                         {"checked operand types", "loan conflict", "loop mutation", "string access", "law failure"})
        for item in entries:
            with self.subTest(item=item["id"]):
                self.assertIn(item["profile"], eh.SUPPORTED_PROFILES)
                self.assertFalse(eh.protected_lines(item["before"], eh.LAW_PREFIXES) - eh.protected_lines(item["after"], eh.LAW_PREFIXES))
                self.assertFalse(eh.protected_lines(item["after"], eh.AUTHORITY_PREFIXES) - eh.protected_lines(item["before"], eh.AUTHORITY_PREFIXES))
                self.assertNotEqual(item["before"], item["after"])

    @unittest.skipUnless(tokenizers_available(), "pinned tiktoken assets are not cached locally")
    def test_incremental_examples_fit_the_initial_budget(self) -> None:
        _, entries = eh.load_catalog(HERE / "examples.json")
        for item in entries:
            counts = eh.count_member(COUNTER, eh.example_member(item))
            with self.subTest(item=item["id"], counts=counts):
                self.assertLessEqual(max(counts["cl100k_base"], counts["o200k_base"]), eh.DEFAULT_BUDGET)


if __name__ == "__main__":
    unittest.main()
