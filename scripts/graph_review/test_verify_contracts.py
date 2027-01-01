"""Checked source, complete Z3 discharge and concrete witness replay."""

import importlib.util
import io
import json
import os
from pathlib import Path
from types import SimpleNamespace
import subprocess
import sys
import tempfile
import unittest

import call_inventory
import verify_contracts as verify

HERE = Path(__file__).resolve().parent
RECURSION = HERE.parents[1] / "benchmarks/cross-language-v1/vera/recursion"
VARIANT = (HERE / "variant-contract.spx").read_text()
CALLS = (HERE / "variant-calls.spx").read_text()
CLOCK = (HERE / "variant-recursion.spx").read_text()
LONG = (HERE / "variant-induction.spx").read_text()
SIGNED = """module signed;

@id("signed.calc")
fn calc(x: i64) -> i64
    requires x == -7
    ensures result == -21
{
    (x / 3) * 10 + (x % 3)
}

@id("app.main")
fn main() -> i64
    ensures result == -21
{
    calc(-7)
}
"""


class Selection(unittest.TestCase):
    def test_batch_refuses_drift_before_publication(self):
        from unittest.mock import patch
        import graph_batch

        with tempfile.TemporaryDirectory() as work:
            folder = Path(work).resolve()
            first, last = folder / "first", folder / "last"
            tool = folder / "tool"
            for changed in (first, last, tool):
                with self.subTest(changed=changed.name):
                    for path in (first, last, tool):
                        path.write_bytes(b"before")

                    def change(*args):
                        changed.write_bytes(b"after!")
                        return {"status": "proved"}

                    with (
                        patch.object(verify, "tool_ids", return_value={}),
                        patch.object(graph_batch, "CompiledGraphs") as graphs,
                        patch.object(
                            verify, "_analyze", return_value={"status": "proved"}
                        ),
                        patch.object(verify, "_isolated_item", side_effect=change),
                    ):
                        graphs.return_value.take.return_value = (b"{}", "unused")
                        with self.assertRaisesRegex(
                            ValueError, "tool drift|source drift"
                        ):
                            verify.generate_batch(tool, [first, last])
                        graphs.assert_called_once()

    def test_batch_count_limits_before_compilation(self):
        for size in (0, 1, 17):
            with self.subTest(size=size), self.assertRaisesRegex(ValueError, "2 to 16"):
                verify.generate_batch(Path("unused"), [Path("unused")] * size)

    def test_self_and_mutual_calls(self):
        def fn(*names):
            return dict(
                requires_graph=[],
                ensures_graph=[],
                body=[dict(kind="call", callee=name) for name in names],
            )

        self.assertTrue(verify.recursive({"a": fn("a")}))
        self.assertTrue(verify.recursive({"a": fn("b"), "b": fn("a")}))
        self.assertFalse(verify.recursive({"a": fn("b", "c"), "b": fn("c"), "c": fn()}))

    def test_compact_never_truncates(self):
        report = dict(
            engine="calls",
            functions=[],
            templates=[],
            variants=True,
            status="incomplete",
        )
        raw = verify.review.encode(report)
        compact = verify.render(report, True, 2048, raw)
        self.assertEqual(json.loads(compact)["full"], verify.review.digest(raw))
        with self.assertRaisesRegex(ValueError, "response limit"):
            verify.render(report, True, len(compact) - 1)
        with self.assertRaisesRegex(ValueError, "stale receipt"):
            verify.render(report, True, 2048, compact)


class VerdictProjection(unittest.TestCase):
    def test_verdict_exact_single_batch_receipt_and_budget(self):
        first = dict(
            engine="induction",
            status="refuted",
            functions=[
                dict(id="a", status="proved"),
                dict(id="b", status="refuted"),
                dict(id="c", status="incomplete"),
            ],
            templates=[
                dict(id="t1", status="incomplete"),
                dict(id="t2", status="proved"),
            ],
        )
        second = dict(
            engine="calls",
            status="incomplete",
            functions=[dict(id="d", status="incomplete")],
            templates=[],
        )
        batch = dict(
            schema="semaprax.graph-contract-batch.v1",
            status="refuted",
            authority="none",
            runtime_limits_proved=False,
            tools={},
            items=[first, second],
        )
        bad = dict(
            engine="induction",
            status="refuted",
            functions=3,
            templates=2,
            unproved=[["b", "refuted"], ["c", "incomplete"], ["t1", "incomplete"]],
        )
        pending = dict(
            engine="calls",
            status="incomplete",
            functions=1,
            templates=0,
            unproved=[["d", "incomplete"]],
        )
        for report, items in ((first, [bad]), (batch, [bad, pending])):
            with self.subTest(report=report):
                raw = verify.review.encode(report)
                expected = dict(
                    schema="semaprax.graph-contract-verdict.v1",
                    authority="none",
                    runtime_limits_proved=False,
                    status="refuted",
                    full=verify.review.digest(raw),
                    items=items,
                )
                wire = verify.render(
                    report, False, verify.review.MAX_REPORT, raw, verdict=True
                )
                self.assertEqual(json.loads(wire), expected)
                self.assertEqual(
                    verify.render(report, False, len(wire), raw, verdict=True), wire
                )
                with self.assertRaisesRegex(ValueError, "response limit"):
                    verify.render(report, False, len(wire) - 1, raw, verdict=True)
                for stale in (raw + b" ", wire):
                    with self.assertRaisesRegex(ValueError, "stale"):
                        verify.render(
                            report, False, verify.review.MAX_REPORT, stale, verdict=True
                        )

    def test_verdict_cli_exit_status_and_compact_conflict(self):
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as work:
            args = [
                "verify_contracts.py",
                "--compiler",
                "/unused",
                "--scratch",
                work,
                "--source",
                "/unused",
                "--verdict",
            ]
            for status, exit_code in (("proved", 0), ("refuted", 3), ("incomplete", 4)):
                report = dict(engine="calls", status=status, functions=[], templates=[])
                output = io.BytesIO()
                with (
                    self.subTest(status=status),
                    patch.object(sys, "argv", args),
                    patch.object(sys, "stdout", SimpleNamespace(buffer=output)),
                    patch.object(verify, "generate", return_value=report),
                ):
                    self.assertEqual(verify.main(), exit_code)
                self.assertEqual(json.loads(output.getvalue())["status"], status)
            with (
                patch.object(sys, "argv", args + ["--compact"]),
                patch.object(sys, "stderr", io.StringIO()),
                self.assertRaises(SystemExit) as error,
            ):
                verify.main()
            self.assertEqual(error.exception.code, 2)


@unittest.skipUnless(importlib.util.find_spec("z3"), "Z3 required")
class VariantRank(unittest.TestCase):
    def test_payload_order_padding_and_adjacent_scalar(self):
        import induct_variants
        import variant_calls
        import z3

        def bv(n):
            return z3.BitVecVal(n, 64)

        node = {"params": [{"type_id": "State"}, {"type_id": "i64"}]}
        types = {
            "State": (
                None,
                {
                    "Pair": {"z_outer": "i64", "flag": "bool", "a_inner": "i64"},
                    "Single": {"only": "i64"},
                    "Empty": {"enabled": "bool"},
                },
            )
        }
        fields = {
            "z_outer": bv(5),
            "flag": z3.BoolVal(True),
            "a_inner": bv(9),
            "only": bv(-7),
            "enabled": z3.BoolVal(False),
        }
        for tag, expected in ((0, [5, 9, 3]), (1, [7, 0, 3]), (2, [0, 0, 3])):
            with self.subTest(tag=tag):
                case_fields = dict(fields)
                if tag != 0:
                    case_fields.update(z_outer=bv(-5), a_inner=bv(-9), only=bv(7))
                value = variant_calls.Value(bv(tag), case_fields)
                result = induct_variants.rank(node, [value, bv(3)], types)
                self.assertEqual(
                    [z3.simplify(x).as_signed_long() for x in result], expected
                )

        empty_types = {"State": (None, {"Empty": {"enabled": "bool"}})}
        value = variant_calls.Value(bv(0), {"enabled": z3.BoolVal(True)})
        result = induct_variants.rank(node, [value, bv(3)], empty_types)
        self.assertEqual([z3.simplify(x).as_signed_long() for x in result], [0, 3])

    def test_lexicographic_descent_requires_nonnegative_equal_width(self):
        import induct_variants
        import z3

        def bv(n):
            return z3.BitVecVal(n, 64)

        cases = (
            ([2, 1, 4], [1, 9, 4], True),
            ([2, 1, 4], [1, -1, 4], False),
            ([-1, 1, 4], [-2, 9, 4], False),
            ([1, 9, 4], [2, 0, 4], False),
            ([2, 1, 4], [2, 1, 4], False),
        )
        for before, after, expected in cases:
            with self.subTest(before=before, after=after):
                formula = induct_variants.descent(
                    list(map(bv, before)), list(map(bv, after))
                )
                self.assertEqual(z3.is_true(z3.simplify(formula)), expected)
        self.assertIsNone(induct_variants.descent([bv(1)], [bv(0), bv(0)]))
        self.assertIsNone(induct_variants.descent([], []))


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class Installed(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.source = self.root / "input.spx"

    def run_check(self, source, code=0, *extra):
        self.source.write_text(source)
        cmd = [
            sys.executable,
            "-I",
            "-B",
            verify.__file__,
            "--compiler",
            os.environ["SPX"],
            "--source",
            self.source,
            "--scratch",
            self.root,
            *extra,
        ]
        p = subprocess.run(cmd, cwd=self.root, capture_output=True, timeout=120)
        self.assertEqual(self.source.read_text(), source)
        self.assertEqual(p.returncode, code, (p.stderr, p.stdout[-900:]))
        if code == 2:
            self.assertEqual(p.stdout, b"")
            self.assertIn(b"verification refused", p.stderr)
            return
        self.assertEqual(p.stderr, b"")
        data = json.loads(p.stdout)
        self.assertEqual(p.stdout, verify.review.encode(data))
        self.assertEqual(
            data["status"], {0: "proved", 3: "refuted", 4: "incomplete"}[code]
        )
        self.assertFalse(data["runtime_limits_proved"])
        self.assertEqual(data["authority"], "none")
        return data

    def test_batch_receipt_status_and_refusals(self):
        sources = [LONG, LONG.replace("n - 1", "n - 0"), LONG.replace("n - 1", "n - 2")]
        paths = [self.root / f"batch-{i}.spx" for i in range(len(sources))]
        for path, source in zip(paths, sources):
            path.write_text(source)

        def batch(files, code, *extra):
            cmd = [
                sys.executable,
                "-I",
                "-B",
                verify.__file__,
                "--compiler",
                os.environ["SPX"],
                "--scratch",
                self.root,
                "--batch",
                *files,
                "--variant-induction",
                *extra,
            ]
            p = subprocess.run(cmd, cwd=self.root, capture_output=True, timeout=120)
            self.assertEqual(p.returncode, code, (p.stderr, p.stdout[-900:]))
            if code == 2:
                self.assertEqual(p.stdout, b"")
                self.assertIn(b"verification refused", p.stderr)
                return
            self.assertEqual(p.stderr, b"")
            report = json.loads(p.stdout)
            self.assertEqual(p.stdout, verify.review.encode(report))
            self.assertEqual(
                report["status"], {0: "proved", 3: "refuted", 4: "incomplete"}[code]
            )
            self.assertEqual(report["authority"], "none")
            self.assertFalse(report["runtime_limits_proved"])
            return report

        incomplete = batch(paths[:2], 4)
        self.assertEqual(
            [row["status"] for row in incomplete["items"]], ["proved", "incomplete"]
        )
        report = batch(paths, 3)
        self.assertEqual(report["schema"], "semaprax.graph-contract-batch.v1")
        self.assertEqual(
            [row["status"] for row in report["items"]],
            ["proved", "incomplete", "refuted"],
        )
        for source, code, row in zip(sources, (0, 4, 3), report["items"]):
            standalone = self.run_check(source, code, "--variant-induction")
            self.assertEqual(standalone.pop("tools"), report["tools"])
            self.assertEqual(row, standalone)

        receipt = self.root / "batch-receipt.json"
        raw = verify.review.encode(report)
        receipt.write_bytes(raw)
        self.assertEqual(batch(paths, 3, "--verify", receipt), report)
        brief = batch(paths, 3, "--verify", receipt, "--compact")
        self.assertEqual(brief["full"], verify.review.digest(raw))
        self.assertEqual(
            [row["status"] for row in brief["items"]],
            ["proved", "incomplete", "refuted"],
        )
        for full, compact in zip(report["items"], brief["items"], strict=True):
            standalone = verify.review.encode(dict(full, tools=report["tools"]))
            self.assertEqual(compact["full"], verify.review.digest(standalone))
        batch([paths[1], paths[0], paths[2]], 2, "--verify", receipt)
        batch(paths, 2, "--compact", "--max-bytes", "1")
        invalid = self.root / "invalid.spx"
        invalid.write_text("not a valid program")
        batch([paths[0], invalid], 2)

    def test_bitwise_word_helper_batch_and_checked_argument(self):
        library = (HERE.parents[1] / "std/num-overflow/src/overflow.spx").read_text()
        helper = library.split('@id("std.num.overflow.wrapping_mul_add_u32")', 1)[1]
        helper = (
            '@id("std.num.overflow.wrapping_mul_add_u32")'
            + helper.split("\n@id(", 1)[0]
        )
        source = (
            "module word;\n\n"
            + helper
            + """

@id("word.caller")
fn caller(x: i64) -> i64
    ensures result >= 0 && result <= 4294967295
{
    wrapping_mul_add_u32(x, -1, 3)
}

@id("app.main")
fn main() -> i64
    ensures result >= 0 && result <= 4294967295
{
    caller(7)
}
"""
        )
        standalone = self.run_check(source)
        self.assertEqual(standalone["engine"], "calls")
        rows = {row["id"]: row for row in standalone["functions"]}
        self.assertEqual(
            rows["std.num.overflow.wrapping_mul_add_u32"]["dependencies"], []
        )
        self.assertEqual(
            rows["word.caller"]["dependencies"],
            ["std.num.overflow.wrapping_mul_add_u32"],
        )
        self.assertEqual(rows["app.main"]["dependencies"], ["word.caller"])

        brief = verify.render(standalone, True, 2048)
        self.assertEqual(json.loads(brief)["engine"], "calls")

        paths = [self.root / "word-a.spx", self.root / "word-b.spx"]
        for path in paths:
            path.write_text(source)
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                verify.__file__,
                "--compiler",
                os.environ["SPX"],
                "--scratch",
                self.root,
                "--batch",
                *paths,
            ],
            cwd=self.root,
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, 0, (proc.stderr, proc.stdout[-900:]))
        self.assertEqual(proc.stderr, b"")
        batch = json.loads(proc.stdout)
        self.assertEqual(batch["status"], "proved")
        self.assertEqual(standalone.pop("tools"), batch["tools"])
        for item in batch["items"]:
            self.assertEqual(item, standalone)

    def test_bitwise_argument_replays_at_helper_and_caller(self):
        bad = """module word;

@id("word.checked")
fn checked(x: i64) -> i64
    requires x == 9223372036854775807
    ensures result == 0
{
    i64_bit_and(x + 1, 0)
}

@id("app.main")
fn main() -> i64
    ensures result == 0
{
    checked(9223372036854775807)
}
"""
        report = self.run_check(bad, 3)
        self.assertEqual(report["engine"], "calls")
        row = next(row for row in report["functions"] if row["id"] == "word.checked")
        failure = next(o for o in row["obligations"] if o["status"] == "refuted")
        self.assertEqual(failure["args"], ["9223372036854775807"])
        self.assertEqual(failure["replay"]["mode"], "interpreter_trace")
        self.assertEqual(failure["replay"]["status"]["code"], 1)

        caller = next(row for row in report["functions"] if row["id"] == "app.main")
        failed = next(o for o in caller["obligations"] if o["status"] == "refuted")
        self.assertEqual(
            failed["replay"]["failure"]["stack"], ["app.main", "word.checked"]
        )

    def test_bitwise_nested_postcondition_failure(self):
        report = self.run_check(
            source := """module word;
@id("word.flip")
fn flip(x: i64) -> i64 ensures result == x { i64_bit_xor(x, 1) }
@id("app.main")
fn main() -> i64 ensures result == 0 { i64_bit_or(flip(0), 0) }
""",
            3,
        )
        row = next(r for r in report["functions"] if r["id"] == "app.main")
        self.assertEqual(row["dependencies"], ["word.flip"])
        failure = next(
            o["replay"] for o in row["obligations"] if o["status"] == "refuted"
        )
        self.assertEqual(failure["mode"], "interpreter_trace")
        self.assertEqual(failure["failure"]["stack"], ["app.main", "word.flip"])
        self.assertEqual(failure["failure"]["phase"], "ensures")
        self.assertEqual(failure["status"]["code"], 2)
        recursive = self.run_check(
            source.replace("i64_bit_xor(x, 1)", "i64_bit_xor(flip(x), 1)"), 4
        )
        self.assertEqual(recursive["engine"], "induction")
        flip = next(r for r in recursive["functions"] if r["id"] == "word.flip")
        self.assertTrue(
            any(o["reason"] == "rank rejected" for o in flip["obligations"])
        )

    def test_bitwise_recursive_induction_and_masked_overflow(self):
        source = """module word;
@id("word.down")
fn down(n: i64) -> i64
    requires n >= 0
    ensures result == 0
{
    if n == 0 { 0 } else { i64_bit_and(i64_bit_or(down(n - 1), 0), i64_bit_xor(0, -1)) }
}
@id("app.main")
fn main() -> i64 ensures result == 0 { down(3) }
"""
        report = self.run_check(source)
        self.assertEqual(report["engine"], "induction")
        down = next(r for r in report["functions"] if r["id"] == "word.down")
        self.assertTrue(
            any(
                o["phase"] == "decrease"
                and o["status"] == "proved"
                and o["reason"] == "strict descent"
                for o in down["obligations"]
            )
        )
        stalled = self.run_check(source.replace("down(n - 1)", "down(n)"), 4)
        down = next(r for r in stalled["functions"] if r["id"] == "word.down")
        self.assertTrue(
            any(o["reason"] == "rank rejected" for o in down["obligations"])
        )
        self.assertNotIn("replay", down)

        bad = source.replace(
            "if n == 0 { 0 }",
            "if n == 0 { i64_bit_and(9223372036854775807 + n + 1, 0) }",
        )
        failed = self.run_check(bad, 3)
        down = next(r for r in failed["functions"] if r["id"] == "word.down")
        self.assertEqual(down["replay"]["args"], ["0"])
        self.assertEqual(down["replay"]["mode"], "interpreter_trace")
        self.assertEqual(down["replay"]["status"]["code"], 1)

        contract_call = source.replace(
            "requires n >= 0", "requires n >= 0 && i64_bit_and(n, 1) >= 0"
        )
        self.assertEqual(self.run_check(contract_call)["status"], "proved")
        nested_user_call = (
            contract_call.replace("i64_bit_and(n, 1)", "i64_bit_and(identity(n), 1)")
            + '\n@id("word.identity") fn identity(x: i64) -> i64 ensures result == x { x }\n'
        )
        self.run_check(nested_user_call, 2)

    def test_bitwise_recursive_summary_contract_and_receipt(self):
        source = """module word;
@id("word.mask")
fn mask(n: i64, x: i64) -> i64
    requires n >= 0 && x >= 0 && i64_bit_and(x, 1) >= 0
    ensures result == i64_bit_and(x, 255)
    ensures result >= 0 && result <= 255 && i64_bit_or(result, i64_bit_xor(0, 0)) == result
{
    if n == 0 { i64_bit_and(x, 255) } else { mask(n - 1, x) }
}
@id("app.main")
fn main() -> i64 ensures result == 123 { mask(3, 123) }
"""
        report = self.run_check(source)
        self.assertEqual(report["engine"], "induction")
        self.assertTrue(all(row["status"] == "proved" for row in report["functions"]))
        receipt = self.root / "bitwise-induction-receipt"
        receipt.write_bytes(verify.review.encode(report))
        self.assertEqual(self.run_check(source, 0, "--verify", receipt), report)
        self.run_check(source + "\n", 2, "--verify", receipt)

        false_summary = source.replace(
            "ensures result == i64_bit_and(x, 255)",
            "ensures result == i64_bit_and(x, 127)",
        )
        failed = self.run_check(false_summary, 3)
        row = next(r for r in failed["functions"] if r["id"] == "word.mask")
        self.assertEqual(row["replay"]["mode"], "interpreter_trace")
        self.assertEqual(row["replay"]["failure"]["phase"], "ensures")
        self.assertEqual(row["replay"]["status"]["code"], 2)

        unsafe_contract = source.replace(
            "ensures result >= 0 && result <= 255 && i64_bit_or(result, i64_bit_xor(0, 0)) == result",
            "ensures n != 0 || i64_bit_and(result + 9223372036854775807 + 1, 0) == 0",
        )
        failed = self.run_check(unsafe_contract, 3)
        row = next(r for r in failed["functions"] if r["id"] == "word.mask")
        self.assertEqual(row["replay"]["mode"], "interpreter_trace")
        self.assertEqual(row["replay"]["status"]["code"], 1)

    def test_variant_and_exact_replay(self):
        ok = self.run_check(VARIANT)
        self.assertTrue(ok["variants"])
        self.assertEqual(ok["engine"], "calls")
        receipt = self.root / "receipt"
        raw = verify.review.encode(ok)
        receipt.write_bytes(raw)
        brief = self.run_check(
            VARIANT, 0, "--verify", receipt, "--compact", "--max-bytes", "2048"
        )
        self.assertEqual(brief["full"], verify.review.digest(raw))
        bad = VARIANT.replace("n < 0 => n", "n < 0 => 0")
        self.run_check(bad, 2, "--verify", receipt)
        report = self.run_check(bad, 3)
        row = next(i for i in report["functions"] if i["id"] == "choice.step")
        failure = next(i for i in row["obligations"] if i["status"] == "refuted")
        self.assertLess(int(failure["args"][0]), 0)
        self.assertEqual(failure["replay"]["mode"], "interpreter_trace")

    def test_branch_and_payload_evaluation(self):
        # The zero branch must not run the constructor's division, or the guard.
        safe = (
            VARIANT.replace("value: x }", "value: x / x }")
            .replace("result == x", "result >= 0")
            .replace("n < 0", "1 / n < 0")
            .replace("result == 5", "result == 1")
        )
        self.run_check(safe)
        # Discarded payloads must still be evaluated before selecting the wildcard.
        bad = safe.replace("x / x", "x / (x - x)").replace(
            "Choice::Some { value: n } if 1 / n < 0 => n, Choice::Some { value: v } => v, Choice::None {} => 0,",
            "_ => 1,",
        )
        self.run_check(bad, 3)

    def test_variant_signatures_and_witness_replay(self):
        report = self.run_check(CALLS)
        self.assertEqual(report["engine"], "variant_calls")
        self.assertEqual(
            {r["id"] for r in report["functions"]},
            {"choice.step", "choice.make", "app.main"},
        )
        self.assertIn("variant_calls.py", report["tools"]["review"])
        receipt = self.root / "receipt"
        receipt.write_bytes(verify.review.encode(report))
        brief = self.run_check(CALLS, 0, "--verify", receipt, "--compact")
        self.assertEqual(brief["engine"], "variant_calls")
        # main only calls step(Some(5)). Both other cases must still be checked.
        bad = CALLS.replace("n < 0 => n", "n < 0 => 0")
        self.run_check(bad, 2, "--verify", receipt)
        for program, key, case in (
            (bad, "choice.step", "choice.some"),
            (
                CALLS.replace("None {} => 0,", "None {} => 1,"),
                "choice.step",
                "choice.none",
            ),
            (CALLS.replace("n == x", "n != x"), "choice.make", None),
        ):
            with self.subTest(key=key, case=case):
                result = self.run_check(program, 3)
                row = next(r for r in result["functions"] if r["id"] == key)
                failed = next(o for o in row["obligations"] if o["status"] == "refuted")
                self.assertEqual(failed["phase"], "ensures")
                self.assertEqual(failed["replay"]["mode"], "interpreter_wrapper")
                if case:
                    arg = failed["args"][0]
                    self.assertEqual(
                        (arg["variant"], arg["case"]), ("choice.type", case)
                    )
                    if case == "choice.some":
                        self.assertLess(int(arg["fields"]["choice.value"]), 0)
                    else:
                        self.assertEqual(arg["fields"], {})

    def test_signed_calls_and_checked_failures(self):
        result = self.run_check(SIGNED)
        self.assertEqual(result["engine"], "calls")
        self.assertFalse(result["variants"])
        for operation, code in (("/", 4), ("%", 6)):
            program = SIGNED.replace("(x / 3) * 10 + (x % 3)", f"x {operation} (x - x)")
            fault = self.run_check(program, 3)
            failures = [
                o["replay"]["status"]["code"]
                for r in fault["functions"]
                for o in r["obligations"]
                if o["status"] == "refuted"
            ]
            self.assertEqual(failures, [code, code])

    def test_variant_guard_failure_and_domain(self):
        guarded = CALLS.replace("n < 0", "n != 0 && n / n > 0")
        self.run_check(guarded)
        # A guard must not run on None, but must run on Some(0).
        unsafe = guarded.replace("n != 0 && ", "")
        result = self.run_check(unsafe, 3)
        step = next(r for r in result["functions"] if r["id"] == "choice.step")
        failure = next(o for o in step["obligations"] if o["status"] == "refuted")
        self.assertEqual(failure["args"][0]["fields"], {"choice.value": "0"})
        self.assertEqual(failure["replay"]["status"]["code"], 4)
        # A matching precondition may exclude Some(0) while admitting None.
        restricted = unsafe.replace(
            "    ensures match choice",
            "    requires match choice { Choice::Some { value: x } => x != 0, _ => true, }\n"
            "    ensures match choice",
        )
        self.run_check(restricted)
        # A false precondition excludes all cases. Keep main independently valid.
        empty = CALLS.replace(
            "    ensures match choice", "    requires false\n    ensures match choice"
        )
        report = self.run_check(empty.replace("step(make(5))", "5"), 4)
        step = next(r for r in report["functions"] if r["id"] == "choice.step")
        self.assertEqual(step["obligations"][1]["reason"], "empty domain")

    def test_variant_forwarding_and_argument_order(self):
        source = """module pair;

@id("p.pair")
variant Pair {
    @id("p.item")
    Item {
        @id("p.flag")
        flag: bool,
        @id("p.value")
        value: i64,
    },
    @id("p.empty")
    Empty,
}

@id("p.forward")
fn forward(p: Pair, extra: i64) -> Pair
    requires extra > 0
    ensures match result { Pair::Item { flag: b, value: v } => match p { Pair::Item { flag: c, value: w } => b == c && v == w, _ => false, }, Pair::Empty {} => match p { Pair::Empty {} => true, _ => false, }, }
{
    p
}

@id("app.main")
fn main() -> i64
    ensures result == 8
{
    let pair = forward(Pair::Item { value: 8, flag: true }, 1);
    match pair { Pair::Item { flag: yes, value: v } if yes => v, _ => 0, }
}
"""
        self.run_check(source)
        # Faults in earlier fields and arguments precede later arguments and
        # the callee precondition. Field evaluation follows written order.
        for args, code in (
            ("value: 8 / 0, flag: 1 % 0 == 0 }, 1 % 0", 4),
            ("value: 8, flag: true }, 1 % 0", 6),
            ("value: 8, flag: true }, 0", 1),
        ):
            result = self.run_check(
                source.replace("value: 8, flag: true }, 1", args), 3
            )
            main = next(r for r in result["functions"] if r["id"] == "app.main")
            failure = next(o for o in main["obligations"] if o["status"] == "refuted")
            self.assertEqual(failure["replay"]["status"]["code"], code)
            self.assertEqual(
                failure["replay"]["failure"]["stack"],
                ["app.main", "p.forward"] if code == 1 else ["app.main"],
            )

    def test_variant_call_boundaries(self):
        self.run_check(CALLS.replace("n < 0 => n", "n < 0 => step(choice)"), 2)
        raw, _ = verify.review.compile_snapshot(Path(os.environ["SPX"]), CALLS.encode())
        graph = verify.review.decode(raw)
        import variant_calls
        import call_proof

        profile = variant_calls.profile(graph)
        nodes, _ = call_inventory.inventory(graph, variants=True, variant_calls=True)
        root = "choice.step"
        arms = nodes[root]["body"]["tail"]["arms"]
        missing = arms.pop()

        def check_unsupported():
            row = call_proof.prove(nodes, root, lower=profile.lower)
            self.assertEqual(row["status"], "incomplete")
            self.assertTrue(
                all(o["status"] == "incomplete" for o in row["obligations"])
            )

        check_unsupported()
        arms.append(missing)
        arms[0]["pattern"]["fields"][0]["binding"]["type_id"] = "bool"
        check_unsupported()

    def test_variant_induction_beyond_bound_and_receipt(self):
        self.run_check(LONG, 4)
        report = self.run_check(LONG, 0, "--variant-induction")
        self.assertEqual(report["engine"], "variant_induction")
        self.assertNotIn("frames_per_function", report["limits"])
        down = next(r for r in report["functions"] if r["id"] == "clock.down")
        self.assertEqual(down["rank"], [0])
        self.assertTrue(
            any(o["reason"] == "strict descent" for o in down["obligations"])
        )
        receipt = self.root / "proof"
        receipt.write_bytes(verify.review.encode(report))
        brief = self.run_check(
            LONG,
            0,
            "--variant-induction",
            "--verify",
            receipt,
            "--compact",
            "--max-bytes",
            "2048",
        )
        self.assertEqual(brief["full"], verify.review.digest(receipt.read_bytes()))
        self.run_check(
            LONG.replace("count: 64", "count: 65"),
            2,
            "--variant-induction",
            "--verify",
            receipt,
        )
        self.run_check(LONG, 2, "--verify", receipt)
        self.run_check(CALLS, 2, "--variant-induction")

    def test_variant_grid_induction_and_failures(self):
        grid = (HERE / "variant-grid.spx").read_text()
        mode = "--variant-induction"
        report = self.run_check(grid, 0, mode)
        scan = next(r for r in report["functions"] if r["id"] == "grid.scan")
        self.assertEqual(scan["rank"], [0])
        calls = [o for o in scan["obligations"] if o["phase"] == "decrease"]
        self.assertEqual([o["reason"] for o in calls], ["strict descent"] * 2)
        self.assertEqual(len({o["clause"] for o in calls}), 2)
        receipt = self.root / "grid-proof"
        receipt.write_bytes(verify.review.encode(report))
        brief = self.run_check(
            grid, 0, mode, "--verify", receipt, "--compact", "--max-bytes", "2048"
        )
        self.assertEqual(brief["full"], verify.review.digest(receipt.read_bytes()))
        self.run_check(
            grid.replace("columns: 3", "columns: 2"), 2, mode, "--verify", receipt
        )

        # A nondecreasing inner counter, a larger outer counter with a smaller
        # inner one, and a negative rank must all block the caller's proof.
        for change in (
            grid.replace("c - 1", "c"),
            grid.replace(
                "rows: r, mark: m, columns: c - 1", "rows: 1, mark: m, columns: c - 1"
            ),
            grid.replace("c >= 0", "c >= -1"),
        ):
            with self.subTest(change=change):
                blocked = self.run_check(change, 4, mode)
                for row in blocked["functions"]:
                    self.assertEqual(row["status"], "incomplete")
                    self.assertNotIn("replay", row)
                self.assertTrue(
                    any(
                        o["reason"] == "rank rejected"
                        for row in blocked["functions"]
                        for o in row["obligations"]
                    )
                )

        bad = self.run_check(grid.replace("c - 1", "c - 2"), 3, mode)
        scan = next(r for r in bad["functions"] if r["id"] == "grid.scan")
        evidence = scan["replay"]
        self.assertEqual(evidence["args"][0]["fields"]["grid.columns"], "1")
        self.assertEqual(evidence["failure"]["phase"], "requires")
        self.assertEqual(evidence["mode"], "interpreter_wrapper")

    def test_variant_grid_mutual_edges(self):
        grid = (HERE / "variant-grid.spx").read_text()
        prefix, rest = grid.split('@id("grid.scan")')
        scan, main = rest.split('@id("app.main")')
        # Each step crosses functions. Resetting the second coordinate
        # on the outer step is valid in both directions of the cycle.
        mutual = (
            prefix
            + '@id("grid.scan")'
            + scan.replace("=> scan(", "=> next(")
            + '@id("grid.next")'
            + scan.replace("fn scan(", "fn next(")
            + '@id("app.main")'
            + main
        )
        mode = "--variant-induction"
        report = self.run_check(mutual, 0, mode)
        for row in report["functions"]:
            if row["id"] != "app.main":
                self.assertEqual(row["component"], ["grid.next", "grid.scan"])
                self.assertEqual(
                    sum(o["reason"] == "strict descent" for o in row["obligations"]), 2
                )
        stalled = self.run_check(mutual.replace("r - 1", "r", 1), 4, mode)
        self.assertTrue(all(r["status"] == "incomplete" for r in stalled["functions"]))

    def test_variant_induction_checks_descent_and_false_alarms(self):
        incomplete = self.run_check(
            LONG.replace("n - 1", "n - 0"), 4, "--variant-induction"
        )
        self.assertTrue(
            any(
                o["reason"] == "rank rejected"
                for r in incomplete["functions"]
                for o in r["obligations"]
            )
        )
        self.assertFalse(any("replay" in r for r in incomplete["functions"]))
        # A summary permits Idle even though this call returns Tick(0).
        weak = CLOCK.replace("t >= 0 && t <= 7", "t >= 0")
        maybe = self.run_check(weak, 4, "--variant-induction")
        self.assertFalse(any("replay" in r for r in maybe["functions"]))
        broken = LONG.replace("n - 1", "n - 2")
        bad = self.run_check(broken, 3, "--variant-induction")
        down = next(r for r in bad["functions"] if r["id"] == "clock.down")
        evidence = down["replay"]
        self.assertEqual(evidence["args"][0]["fields"]["clock.count"], "1")
        self.assertEqual(evidence["failure"]["phase"], "requires")
        self.assertEqual(evidence["mode"], "interpreter_wrapper")

    def test_variant_induction_distinct_results_and_inactive_edges(self):
        helper = """
@id("clock.read")
fn read(clock: Clock) -> i64
    ensures match clock { Clock::Tick { count: c } => result == c, Clock::Idle {} => result == 0, }
{
    match clock { Clock::Tick { count: n } => n, Clock::Idle {} => 0, }
}

"""
        prefix = LONG.split('@id("app.main")')[0]
        source = (
            prefix
            + helper
            + """@id("app.main")
fn main() -> i64
    ensures result == 1
{
    if read(Clock::Tick { count: 0 }) == read(Clock::Tick { count: 1 }) { 0 } else { 1 }
}
"""
        )
        report = self.run_check(source, 0, "--variant-induction")
        main = next(r for r in report["functions"] if r["id"] == "app.main")
        sites = [o["clause"] for o in main["obligations"] if o["phase"] == "dependency"]
        self.assertEqual(len(set(sites)), 2)
        # If both postconditions constrained one symbolic slot, they would
        # imply anything, including this false result.
        bad = self.run_check(
            source.replace("result == 1", "result == 0"), 3, "--variant-induction"
        )
        self.assertEqual(
            next(r for r in bad["functions"] if r["id"] == "app.main")["replay"][
                "status"
            ]["code"],
            2,
        )
        skipped = LONG.replace(
            "=> down(Clock::Tick { count: n - 1 })",
            "=> if n < 0 { down(Clock::Tick { count: -1 }) } else { down(Clock::Tick { count: n - 1 }) }",
        )
        self.run_check(skipped, 0, "--variant-induction")
        self.run_check(
            skipped.replace("if n < 0", "if n > 0"), 3, "--variant-induction"
        )

    def test_variant_induction_mutual_and_dependency_closure(self):
        prefix, rest = LONG.split('@id("clock.down")')
        body, main = rest.split('@id("app.main")')
        left = body.replace("=> down(", "=> next(")
        right = body.replace("fn down(", "fn next(")
        mutual = (
            prefix
            + '@id("clock.down")'
            + left
            + '@id("clock.next")'
            + right
            + '@id("app.main")'
            + main
        )
        ok = self.run_check(mutual, 0, "--variant-induction")
        for r in ok["functions"]:
            if r["id"] != "app.main":
                self.assertEqual(r["component"], ["clock.down", "clock.next"])
        bad = self.run_check(
            mutual.replace("n - 1", "n - 0", 1), 4, "--variant-induction"
        )
        self.assertTrue(all(r["status"] == "incomplete" for r in bad["functions"]))
        impossible = LONG.replace("r == 0", "r != r").replace(
            "Idle {} => true, }\n{", "Idle {} => false, }\n{"
        )
        refuted = self.run_check(impossible, 3, "--variant-induction")
        self.assertFalse(any(r["status"] == "proved" for r in refuted["functions"]))

    def test_recursive_variant_at_bound_and_cutoff(self):
        report = self.run_check(CLOCK)
        self.assertEqual(report["engine"], "variant_recursion")
        self.assertEqual(report["limits"]["frames_per_function"], 8)
        receipt = self.root / "receipt"
        receipt.write_bytes(verify.review.encode(report))
        brief = self.run_check(CLOCK, 0, "--verify", receipt, "--compact")
        self.assertEqual(brief["engine"], "variant_recursion")
        for program in (
            CLOCK.replace("t <= 7", "t <= 8"),
            CLOCK.replace("n - 1", "n - 0"),
            CLOCK.replace(
                "down(Clock::Tick { count: n - 1 })",
                "{ let ignored = down(Clock::Tick { count: n - 0 }); Clock::Idle {} }",
            ),
        ):
            with self.subTest(program=program):
                result = self.run_check(program, 4)
                down = next(r for r in result["functions"] if r["id"] == "clock.down")
                cutoff = next(o for o in down["obligations"] if o["phase"] == "body")
                self.assertEqual(cutoff["status"], "incomplete")
                self.assertEqual(cutoff["reason"], "recursion limit")
                self.assertNotIn("replay", cutoff)
                self.assertGreater(int(cutoff["args"][0]["fields"]["clock.count"]), 0)
        self.run_check(CLOCK.replace("t <= 7", "t <= 8"), 2, "--verify", receipt)

    def test_recursive_variant_prefers_shallow_failure_over_cutoff(self):
        # Every positive Tick loops. Main uses 3 and cannot expose the
        # division by zero in the other constructor.
        source = CLOCK.replace("n - 1", "n - 0").replace(
            "=> Clock::Idle {},", "=> Clock::Tick { count: 1 / 0 },"
        )
        report = self.run_check(source, 3)
        rows = {r["id"]: r for r in report["functions"]}
        self.assertEqual(rows["app.main"]["status"], "incomplete")
        failure = next(
            o for o in rows["clock.down"]["obligations"] if o["phase"] == "body"
        )
        self.assertEqual(failure["status"], "refuted")
        self.assertEqual(failure["args"][0]["case"], "clock.idle")
        self.assertEqual(failure["replay"]["status"]["code"], 4)
        receipt = self.root / "mixed.json"
        receipt.write_bytes(verify.review.encode(report))
        self.run_check(source, 3, "--verify", receipt)

    def test_recursive_variant_scalar_result_and_negative_payload(self):
        source = CALLS.replace("n < 0 => n", "n < 0 => step(Choice::Some { value: 0 })")
        self.run_check(source.replace("result == v", "result >= 0"))
        # The nested frame passes the same clause that fails in the root.
        bad = self.run_check(source, 3)
        row = next(r for r in bad["functions"] if r["id"] == "choice.step")
        failure = next(o for o in row["obligations"] if o["status"] == "refuted")
        self.assertEqual(failure["phase"], "ensures")
        self.assertLess(int(failure["args"][0]["fields"]["choice.value"]), 0)
        self.assertEqual(failure["replay"]["failure"]["stack"], ["choice.step"])

    def test_recursive_variant_replays_nested_faults(self):
        for program, phase, code in (
            (CLOCK.replace("n - 1", "n - 2"), "requires", 1),
            (
                CLOCK.replace(
                    "count: v } => Clock::Tick { count: v",
                    "count: v } => Clock::Tick { count: 1",
                ),
                "ensures",
                2,
            ),
            (CLOCK.replace("n > 0", "n / n > 0"), "body", 4),
        ):
            with self.subTest(phase=phase):
                report = self.run_check(program, 3)
                for row in report["functions"]:
                    ob = next(o for o in row["obligations"] if o["status"] == "refuted")
                    evidence = ob["replay"]
                    self.assertEqual(evidence["failure"]["phase"], phase)
                    self.assertEqual(evidence["status"]["code"], code)
                    if row["id"] == "clock.down":
                        self.assertEqual(ob["args"][0]["case"], "clock.tick")
                        self.assertEqual(evidence["mode"], "interpreter_wrapper")
                    else:
                        self.assertEqual(evidence["mode"], "interpreter_trace")
                        self.assertGreaterEqual(
                            evidence["failure"]["stack"].count("clock.down"), 2
                        )

    def test_recursive_variant_guard_and_unsupported_cycle(self):
        # A skipped guard operand and the Idle arm must never demand a call.
        self.run_check(CLOCK.replace("n > 0", "n > 0 && n / n > 0"))
        helper = """
@id("clock.again")
fn again(clock: Clock) -> Clock
    ensures true
{
    down(clock)
}
"""
        self.run_check(CLOCK.replace("=> down(", "=> again(") + helper, 2)

    def test_same_tag_merge_and_nested_match(self):
        branches = VARIANT.replace(
            "Choice::None {} } else", "Choice::Some { value: 0 } } else"
        ).replace(
            "n < 0 => n,",
            "n < 0 => match Choice::Some { value: n } { Choice::Some { value: q } => q, _ => 0, },",
        )
        self.run_check(branches)
        self.run_check(branches.replace("value: 0", "value: 1"), 3)

    def test_explicit_field_order_and_mixed_types(self):
        source = """module pair;

@id("p.pair")
variant Pair {
    @id("p.item")
    Item {
        @id("p.flag")
        flag: bool,
        @id("p.value")
        value: i64,
    },
    @id("p.empty")
    Empty,
}

@id("app.main")
fn main() -> i64
    ensures result == 8
{
    let pair = Pair::Item { value: 8, flag: true };
    match pair { Pair::Item { flag: yes, value: v } => if yes { v } else { 0 }, Pair::Empty {} => 0, }
}
"""
        self.run_check(source)
        # Declared field order is flag, value. Source order selects division
        # failure before the remainder failure in the boolean field.
        bad = source.replace("value: 8, flag: true", "value: 8 / 0, flag: 1 % 0 == 0")
        report = self.run_check(bad, 3)
        failed = next(
            o for o in report["functions"][0]["obligations"] if o["status"] == "refuted"
        )
        self.assertEqual(failed["replay"]["status"]["code"], 4)

    def test_variant_recursive_call_runs_only_in_the_selected_arm(self):
        recursive = (
            VARIANT.replace(
                "ensures result == x", "requires x >= 0\n    ensures result == 0"
            )
            .replace("n < 0 => n,", "n > 0 => step(n - 1),")
            .replace("result == 5", "result == 0")
        )
        self.assertEqual(self.run_check(recursive)["engine"], "induction")
        self.run_check(recursive.replace("step(n - 1)", "step(n - 2)"), 3)

    def test_induction_and_stuck_measure(self):
        for name, code in (("good", 0), ("bad_step", 3), ("stuck", 4), ("mutual", 0)):
            with self.subTest(name=name):
                result = self.run_check((RECURSION / (name + ".spx")).read_text(), code)
                self.assertEqual(result["engine"], "induction")

    def test_unsupported_boundary(self):
        self.run_check(
            VARIANT.replace("value: i64", "value: string")
            .replace("value: x }", 'value: "test" }')
            .replace("n < 0 => n", "x < 0 => x")
            .replace("value: v } => v", "value: v } => x"),
            2,
        )
        graph, _ = verify.review.compile_snapshot(
            Path(os.environ["SPX"]), VARIANT.encode()
        )
        checked = verify.review.decode(graph)
        with self.assertRaises(ValueError):
            call_inventory.inventory(checked)
        node = next(n for n in checked["nodes"] if n["id"] == "choice.step")
        node["body"]["tail"]["arms"].pop()
        with self.assertRaisesRegex(ValueError, "missing unguarded"):
            call_inventory.inventory(checked, variants=True)


if __name__ == "__main__":
    unittest.main()
