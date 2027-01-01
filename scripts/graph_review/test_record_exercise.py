"""Opt-in optional-text record exercise, receipt and interpreter controls."""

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
sys.path.insert(0, str(HERE))
import test_record_text  # noqa: E402

sys.path.pop(0)

SOURCE = (
    test_record_text.fixture(
        r'if string_starts_with(text, "é🙂") || string_starts_with(text, "\u{0}\"\\") { string_len(text) } else { 0 }'
    )
    .replace("-> bool", "-> i64")
    .replace("ensures result == true", "ensures result >= 0")
    .replace("None => true", "None => 0")
    .replace(
        '@id("textproof.title") title: Option<string>,',
        '@id("textproof.title") title: Option<string>, @id("textproof.count") count: i64, @id("textproof.enabled") enabled: bool, @id("textproof.plain") plain: string,',
    )
    .replace("Doc { title }", "Doc { title, count, enabled, plain }")
)


def title(case):
    fields = case["fields"]
    assert all(set(field) == {"id", "value"} for field in fields)
    values = {field["id"]: field["value"] for field in fields}
    assert set(values) == {
        "textproof.title",
        "textproof.count",
        "textproof.enabled",
        "textproof.plain",
    }
    assert isinstance(values["textproof.count"], str)
    assert values["textproof.enabled"] in ("true", "false")
    assert set(values["textproof.plain"]) == {"text"} and isinstance(
        values["textproof.plain"]["text"], str
    )
    return values["textproof.title"]


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class RecordExercise(unittest.TestCase):
    def test_wrong_ownership_tag_and_payload_are_rejected(self):
        sys.path.insert(0, str(HERE))
        self.addCleanup(sys.path.pop, 0)
        import exercise_record_run as runner
        import review

        argument = 'Doc { title: Some("é🙂"), count: -1, enabled: false, plain: "" }'
        wrapped = (
            SOURCE + f'\n@id("check.helper") fn tester()->i64 {{ check({argument}) }}\n'
        )
        graph = review.decode(review.compile_snapshot(Path(SPX), wrapped.encode())[0])
        helper = next(n for n in graph["nodes"] if n["id"] == "check.helper")
        fields = helper["body"]["tail"]["args"][0]["fields"]
        expr = fields[0]["value"]
        ty = expr["type_id"]
        expected = {"case": "core.option.some", "value": {"text": "é🙂"}}
        runner._check_field(expr, ty, expected)
        runner._check_field(fields[1]["value"], "i64", "-1")
        payload = expr["fields"][0]
        for altered in [
            dict(expr, ownership_mode="value"),
            dict(expr, variant="wrong.option"),
            dict(expr, case="core.option.none"),
            dict(expr, fields=[dict(payload, field="other.value")]),
            dict(
                expr, fields=[dict(payload, value=dict(payload["value"], value="é🙃"))]
            ),
        ]:
            with self.assertRaises(ValueError):
                runner._check_field(altered, ty, expected)
        with self.assertRaises(ValueError):
            runner._literal("string", {"text": "é" * 129})

    def test_optional_text_cases_replay_and_tampering(self):
        with tempfile.TemporaryDirectory(prefix="record-exercise-") as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "full.json"
            source.write_text(SOURCE)

            def run(code, *extra):
                out = subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        SOLVER,
                        "--scratch",
                        str(root),
                        "--exercise",
                        "--exercise-limit",
                        "16",
                        "--strict-coverage",
                        "--full",
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, code, (out.stdout[-1000:], out.stderr))
                if code == 2:
                    self.assertEqual(out.stdout, b"")
                    return None, None
                return out.stdout, json.loads(out.stdout)

            raw, report = run(0)
            self.assertEqual(report["analysis"]["status"], "proved")
            self.assertEqual(report["exercise"]["status"], "passed")
            row = next(
                r
                for r in report["exercise"]["functions"]
                if r["id"] == "textproof.check"
            )
            values = [title(case) for case in row["cases"]]
            self.assertIn({"case": "core.option.none"}, values)
            texts = [
                v["value"]["text"] for v in values if v["case"] == "core.option.some"
            ]
            self.assertIn("", texts)
            self.assertIn("é🙂", texts)
            self.assertTrue(
                any("\x00" in text and '"' in text and "\\" in text for text in texts)
            )
            self.assertTrue(any(len(text.encode("utf-8")) == 256 for text in texts))
            self.assertTrue(
                {"0", "3", "6"}.issubset({c["expected"] for c in row["cases"]})
            )
            for case in row["cases"]:
                self.assertEqual(
                    case.get("boolean_result", case["actual"]["value"]),
                    case["expected"],
                )
            receipt.write_bytes(raw)
            replay, _ = run(0, "--replay", receipt)
            self.assertEqual(replay, raw)
            changed = json.loads(raw)
            target = next(
                r
                for r in changed["exercise"]["functions"]
                if r["id"] == "textproof.check"
            )
            field = next(
                f for f in target["cases"][0]["fields"] if f["id"] == "textproof.title"
            )
            field["value"] = {"case": "core.option.none"}
            if target["cases"][0] == row["cases"][0]:
                field["value"] = {"case": "core.option.some", "value": {"text": ""}}
            receipt.write_text(
                json.dumps(
                    changed, ensure_ascii=False, sort_keys=True, separators=(",", ":")
                )
                + "\n"
            )
            run(2, "--replay", receipt)

    def test_mixed_and_narrow_domains(self):
        # The same proof engine checks scalar and record declarations. The
        # record can only be exercised by satisfying both narrow constraints.
        text = (
            SOURCE.replace(
                "    ensures result >= 0",
                "    requires d.count == 412345 && string_len(d.plain) == 6\n    ensures result >= 0",
            )
            + """
@id("other.flag") fn flag(b:bool) -> bool ensures result == !b { !b }
@id("other.narrow") fn narrow(x:i64) -> i64 requires x == 412345 ensures result == x { x }
@id("other.identity") fn identity(x:i64) -> i64 ensures result == x { x }
"""
        )
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "proof.json"
            source.write_text(text)

            def run(*extra):
                return subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        SOLVER,
                        "--scratch",
                        str(root),
                        "--exercise",
                        "--exercise-seed",
                        "7",
                        "--exercise-limit",
                        "24",
                        "--strict-coverage",
                        "--full",
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )

            first = run()
            self.assertEqual(first.returncode, 0, (first.stdout[-800:], first.stderr))
            report = json.loads(first.stdout)
            self.assertEqual(report["analysis"]["status"], "proved")
            self.assertEqual(report["exercise"]["covered"], 4)
            self.assertLessEqual(report["exercise"]["executions"], 24)
            rows = {r["id"]: r["cases"] for r in report["exercise"]["functions"]}
            self.assertEqual(
                {(c["args"][0], c["actual"]["value"]) for c in rows["other.flag"]},
                {("true", "false"), ("false", "true")},
            )
            self.assertTrue(
                any(c["origin"] == "seeded" for c in rows["other.identity"])
            )
            (narrow,) = rows["other.narrow"]
            self.assertEqual(
                (narrow["origin"], narrow["args"], narrow["actual"]["value"]),
                ("solver", ["412345"], "412345"),
            )
            (record,) = rows["textproof.check"]
            self.assertEqual(record["origin"], "solver")
            fields = {f["id"]: f["value"] for f in record["fields"]}
            self.assertEqual(fields["textproof.count"], "412345")
            self.assertEqual(len(fields["textproof.plain"]["text"].encode()), 6)
            receipt.write_bytes(first.stdout)
            again = run("--replay", receipt)
            self.assertEqual((again.returncode, again.stdout), (0, first.stdout))
            source.write_text(text + "\n")
            refused = run("--replay", receipt)
            self.assertEqual((refused.returncode, refused.stdout), (2, b""))

    def test_wrong_multibyte_expected_is_caught_by_real_interpreter(self):
        sys.path.insert(0, str(HERE))
        self.addCleanup(sys.path.pop, 0)
        import compiler_verify
        import exercise_records
        import regression

        select = exercise_records.select

        def wrong(*args, **kwargs):
            cases, reason = select(*args, **kwargs)
            for case in cases:
                value = title(case)
                if (
                    value.get("case") == "core.option.some"
                    and value["value"]["text"] == "é🙂"
                ):
                    case["expected"] = "2"
            return cases, reason

        with tempfile.TemporaryDirectory(prefix="record-exercise-model-") as work:
            root = Path(work).resolve()
            source = root / "input.spx"
            source.write_text(SOURCE)
            with (
                patch.object(exercise_records, "select", side_effect=wrong),
                patch.object(regression.tempfile, "tempdir", str(root)),
            ):
                code, wire = compiler_verify.verify(
                    Path(SPX), source, "full", exercise_limit=16, strict_coverage=True
                )
            self.assertEqual(code, 3)
            report = json.loads(wire)
            self.assertEqual(report["analysis"]["status"], "proved")
            self.assertEqual(report["exercise"]["status"], "contradicted")
            mismatch = report["exercise"]["contradiction"]
            self.assertEqual(
                title(mismatch), {"case": "core.option.some", "value": {"text": "é🙂"}}
            )
            self.assertNotEqual(
                mismatch["expected"],
                mismatch.get("boolean_result", mismatch["actual"]["value"]),
            )
            self.assertEqual(mismatch["actual"]["value"], "6")
            self.assertTrue(mismatch["interpreter"])


if __name__ == "__main__":
    unittest.main()
