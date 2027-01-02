"""Opt-in Option and UTF-8 record results, with exact interpreter replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
SPX = os.environ.get("SPX", "")
SOLVER = str(Path(sys.executable).absolute())
WORD = '{ if f.flag { "é" } else { "zz" } }'
TITLE = "Some(t) => string_len(t) >= 0, None => true,"
SOURCE = """module results;
@id("results.flag") record Flag { @id("results.flag.flag") flag: bool, @id("results.flag.n") n: i64, }
@id("results.doc") record Doc { @id("results.doc.title") title: Option<string>, @id("results.doc.name") name: string, @id("results.doc.n") n: i64, }
@id("results.label") fn label(f: Flag) -> Option<string>
    ensures match borrow result { Some(t) => if f.flag { t == "é" } else { t == "" && f.n >= 0 }, None => !f.flag && f.n < 0, }
{ if f.flag { Some("é") } else { if f.n < 0 { None } else { Some("") } } }
@id("results.word") fn word(f: Flag) -> string
    ensures if f.flag { result == "é" } else { result == "zz" }
{ if f.flag { "é" } else { "zz" } }
@id("results.amount") fn amount(f: Flag) -> Option<i64>
    ensures match result { Some(v) => f.flag && v == f.n, None => !f.flag, }
{ if f.flag { Some(f.n) } else { None } }
@id("results.mark") fn mark(f: Flag) -> Option<bool>
    ensures match result { Some(v) => f.n >= 0 && v == f.flag, None => f.n < 0, }
{ if f.n < 0 { None } else { Some(f.flag) } }
@id("results.title") fn take_title(d: own Doc) -> Option<string>
    ensures match borrow result { Some(t) => string_len(t) >= 0, None => true, }
{ match own d { Doc { title, name, n } => title, } }
@id("results.name") fn take_name(d: own Doc) -> string
    ensures string_len(result) >= 0
{ match own d { Doc { title, name, n } => name, } }
@id("app.main") fn main() -> i64 { 0 }
"""
TARGETS = ("label", "word", "amount", "mark", "title", "name")


def some(value):
    return {"case": "core.option.some", "value": value}


NONE = {"case": "core.option.none"}


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class RecordResults(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="record-results-")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        sys.path.insert(0, str(HERE))
        self.addCleanup(sys.path.remove, str(HERE))

    def verify(self, text, code, *extra):
        source = self.root / "input.spx"
        source.write_text(text, encoding="utf-8")
        result = subprocess.run(
            [
                SPX,
                "verify",
                "--contracts",
                str(source),
                "--solver",
                SOLVER,
                "--scratch",
                str(self.root),
                "--full",
                *map(str, extra),
            ],
            cwd=self.root,
            capture_output=True,
            timeout=240,
        )
        self.assertEqual(
            result.returncode, code, (result.stdout[-1000:], result.stderr)
        )
        if code == 2:
            self.assertEqual(result.stdout, b"")
            return None, None
        return result.stdout, json.loads(result.stdout)

    def changed(self, old, new):
        self.assertEqual(SOURCE.count(old), 1, old)
        return SOURCE.replace(old, new)

    def refuted(self, text, name):
        raw, report = self.verify(text, 3)
        row = next(
            r for r in report["analysis"]["functions"] if r["id"] == f"results.{name}"
        )
        self.assertEqual(row["status"], "refuted")
        replay = row["witness"]["replay"]
        self.assertEqual(replay["mode"], "interpreter_trace")
        self.assertEqual(replay["phase"], "ensures")
        self.assertEqual(replay["status"]["domain_id"], "semaprax.contract.v1")
        self.assertEqual(replay["status"]["code"], 2)
        return raw, row["witness"]["argument"]

    def test_replay_rejects_mutated_record_witness(self):
        import copy
        import record_results

        row = dict(
            id="r",
            kind="record",
            type_id="R",
            name="R",
            persistent=True,
            identity_origin="explicit",
            fields=["r.a", "r.b"],
        )
        fields = [
            dict(id="r.a", kind="field", owner="r", index=0, name="a", type_id="i64"),
            dict(id="r.b", kind="field", owner="r", index=1, name="b", type_id="bool"),
        ]
        graph = dict(nodes=[row, *fields])
        node = dict(params=[dict(type_id="R", ownership_mode="value")])
        record = dict(
            kind="construct_record",
            record="r",
            type_id="R",
            ownership_mode="value",
            fields=[
                dict(
                    field="r.a",
                    value=dict(
                        kind="int", type_id="i64", ownership_mode="value", value="7"
                    ),
                ),
                dict(
                    field="r.b",
                    value=dict(
                        kind="bool", type_id="bool", ownership_mode="value", value=True
                    ),
                ),
            ],
        )
        call = dict(args=[record])
        record_results.check_argument(graph, node, call, "R { a: 7, b: true }")
        for mutate in (
            lambda r: r["fields"][0]["value"].update(value="8"),
            lambda r: r["fields"][0].update(field="r.b"),
            lambda r: r["fields"].reverse(),
        ):
            hostile = copy.deepcopy(record)
            mutate(hostile)
            with self.assertRaises(ValueError):
                record_results.check_argument(
                    graph, node, dict(args=[hostile]), "R { a: 7, b: true }"
                )

    def test_exact_solver_text_witness_reconstruction(self):
        from types import SimpleNamespace
        import exercise_record_values

        inputs = SimpleNamespace(
            fields=[("text", "string", False), ("maybe", "string", True)], choices=[""]
        )
        values = exercise_record_values._from_solver(
            inputs, ["6", "é🙂", "true", "0", ""], exact=True
        )
        self.assertEqual(values, [{"text": "é🙂"}, some({"text": ""})])
        with self.assertRaises(ValueError):
            exercise_record_values._from_solver(
                inputs, ["1", None, "false", "0", None], exact=True
            )

    def test_proof_exact_cases_and_receipt_replay(self):
        options = ("--exercise", "--exercise-limit", "30", "--strict-coverage")
        raw, report = self.verify(SOURCE, 0, *options)
        self.assertEqual(report["status"], "proved")
        rows = {r["id"]: r for r in report["analysis"]["functions"]}
        self.assertEqual(
            rows["results.title"]["owned_result"],
            dict(
                type_id="nominal:11:core.option:1:6:string", tag=True, payload="string"
            ),
        )
        self.assertEqual(rows["results.word"]["text_model"], "utf8_bytes")
        cases = {r["id"]: r["cases"] for r in report["exercise"]["functions"]}
        self.assertEqual(set(cases), {f"results.{name}" for name in TARGETS})
        for group in cases.values():
            self.assertTrue(group)
            for case in group:
                self.assertIs(case["exact_result_match"], True)
                self.assertNotIn("result_mismatch", case)
        titles = [case["expected"] for case in cases["results.title"]]
        for expected in (NONE, some({"text": ""}), some({"text": "é🙂"})):
            self.assertIn(expected, titles)

        receipt = self.root / "receipt.json"
        receipt.write_bytes(raw)
        again, _ = self.verify(SOURCE, 0, *options, "--replay", receipt)
        self.assertEqual(again, raw)
        altered = json.loads(raw)
        altered["exercise"]["functions"][0]["cases"][0]["expected"] = NONE
        receipt.write_text(
            json.dumps(altered, sort_keys=True, separators=(",", ":")) + "\n"
        )
        self.verify(SOURCE, 2, *options, "--replay", receipt)

    def test_wrong_branch_tag_and_inexact_text_are_refuted(self):
        # Both words have two bytes, so a length check cannot see this swap.
        swapped = self.changed(WORD, '{ if f.flag { "zz" } else { "é" } }')
        raw, _ = self.refuted(swapped, "word")
        receipt = self.root / "refuted.json"
        receipt.write_bytes(raw)
        self.assertEqual(self.verify(swapped, 3, "--replay", receipt)[0], raw)

        # An absent value is not an empty string.
        tag = self.changed(
            'if f.n < 0 { None } else { Some("") }',
            'if f.n < 0 { Some("") } else { Some("") }',
        )
        self.refuted(tag, "label")

        for predicate in (
            'if string_len(t) == 2 { t == "é" } else { true }',
            'if string_len(t) == 4 && string_starts_with(t, "é") { t == "éé" } else { true }',
        ):
            with self.subTest(predicate=predicate):
                weak = self.changed(TITLE, f"Some(t) => {predicate}, None => true,")
                _, argument = self.refuted(weak, "title")
                self.assertIn("title: Some(", argument)

    def test_ownership_unsupported_and_unknown_fail_closed(self):
        twice = SOURCE + (
            '@id("results.twice") fn twice(d: own Doc) -> string\n'
            "    ensures string_len(result) >= 0\n"
            "{ let first = take_name(d); let second = take_name(d); second }\n"
        )
        self.verify(twice, 2)
        other = SOURCE + (
            '@id("results.other") fn other(f: Flag) -> Result<i64, string>\n'
            "    ensures f.n == f.n\n"
            '{ if f.flag { Ok(f.n) } else { Err("no") } }\n'
        )
        _, report = self.verify(other, 4)
        reasons = {r["id"]: r["reason"] for r in report["analysis"]["functions"]}
        self.assertEqual(reasons["results.other"], "unsupported_record_signature")

        import compiler_verify
        import record_contracts

        source = self.root / "unknown.spx"
        source.write_text(SOURCE, encoding="utf-8")
        with patch.object(
            record_contracts, "solve", return_value=("unknown", None, None)
        ):
            code, raw = compiler_verify.verify(Path(SPX), source, "full")
        self.assertEqual(code, 4)
        self.assertEqual(
            [r["reason"] for r in json.loads(raw)["analysis"]["functions"]],
            ["solver_unknown"] * len(TARGETS),
        )

    def test_wrapper_distinguishes_payload_and_tag(self):
        import review
        import verify_contracts

        verify_contracts.tool_ids()
        import exercise_record_run as runner

        compiler, data = Path(SPX), SOURCE.encode("utf-8")
        raw, binary = review.compile_snapshot(compiler, data)
        graph = review.decode(raw)
        nodes = {n["id"]: n for n in graph["nodes"]}

        def observe(name, flag, n, expected):
            case = dict(
                args=[f"Flag {{ flag: {flag}, n: {n} }}"],
                expected=expected,
                origin="control",
                fields=[
                    dict(id="results.flag.flag", value=flag),
                    dict(id="results.flag.n", value=n),
                ],
            )
            return runner.run(
                compiler, self.root, data, binary, graph, nodes[name], case
            )

        for name, flag, n, expected, mismatch in (
            ("results.label", "true", "0", some({"text": "é"}), None),
            ("results.label", "true", "0", some({"text": "zz"}), "payload"),
            ("results.label", "true", "0", NONE, "tag"),
            ("results.label", "false", "0", some({"text": ""}), None),
            ("results.label", "false", "0", NONE, "tag"),
            ("results.label", "false", "-1", some({"text": ""}), "tag"),
            ("results.word", "true", "0", {"text": "é"}, None),
            ("results.word", "true", "0", {"text": "zz"}, "payload"),
            ("results.amount", "true", "-3", some("-3"), None),
            ("results.amount", "true", "-3", some("3"), "payload"),
            ("results.mark", "true", "-1", some("true"), "tag"),
        ):
            with self.subTest(name=name, expected=expected):
                found = observe(name, flag, n, expected)
                self.assertIs(found["exact_result_match"], mismatch is None)
                self.assertEqual(found.get("result_mismatch"), mismatch)
        with self.assertRaises(ValueError):
            observe("results.word", "true", "0", {"text": "é" * 129})


if __name__ == "__main__":
    unittest.main()
