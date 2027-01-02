"""Controls for the scalar operation inventory and differential checker.

The offline cases need Z3 only. Set an absolute SPX to run checked source, and
CLANG and NODE as well to run the backend representatives.
"""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
HAS_Z3 = importlib.util.find_spec("z3") is not None
if HAS_Z3:
    import z3

    import call_terms
    import operation_backends as backends
    import operation_coverage as coverage
    import operation_inventory as ops

    class UnsignedDivision(call_terms.Lowerer):
        """Wrong value: signed division encoded as unsigned."""

        def expr(self, e, env, expected, depth=0):
            value, safe = super().expr(e, env, expected, depth)
            if e.get("kind") == "binary" and e["op"] == "/" and expected == "i64":
                left, _ = super().expr(e["left"], env, "i64", depth + 1)
                right, _ = super().expr(e["right"], env, "i64", depth + 1)
                return z3.UDiv(left, right), safe
            return value, safe

    class TotalDivision(call_terms.Lowerer):
        """Wrong definedness: division never fails."""

        def expr(self, e, env, expected, depth=0):
            value, safe = super().expr(e, env, expected, depth)
            if e.get("kind") == "binary" and e["op"] == "/" and expected == "i64":
                return value, z3.BoolVal(True)
            return value, safe


SPX = os.environ.get("SPX", "")
CLANG, NODE = os.environ.get("CLANG", ""), os.environ.get("NODE", "")


def compare(nodes, args, lowerer=None):
    """Compare the encoder with the replay evaluator, without a compiler."""
    options = {"lowerer": lowerer} if lowerer else {}
    solver = coverage.predict(nodes, "probe", args, **options)
    evaluator = coverage.evaluate(nodes, "probe", args)
    return [
        field
        for field in ("kind", "value", "events")
        if solver.get(field) != evaluator.get(field)
    ]


@unittest.skipUnless(HAS_Z3, "local z3-solver required")
class Inventory(unittest.TestCase):
    def problems(self, **options):
        return {(p["kind"], p["subject"]) for p in ops.check(**options)["problems"]}

    def test_current_encoders_are_complete(self):
        report = ops.check()
        self.assertEqual(report["problems"], [])
        self.assertEqual(report["status"], "complete")
        self.assertTrue(all(report["supported"].values()))
        self.assertLessEqual(ops.FAULTING, set(report["supported"]))
        self.assertIn("float_terms", report["excluded_encoders"])

    def test_registered_inventories_need_no_compiler(self):
        with mock.patch.object(subprocess, "Popen", side_effect=AssertionError):
            report = coverage.all_inventories()
        self.assertEqual(report["status"], "complete", report["problems"])
        self.assertEqual(
            set(report["families"]),
            {
                "scalar",
                "data",
                "floats",
                "folds",
                "induction",
                "joins",
                "lists",
                "map_scalars",
                "tuples",
                "variants",
            },
        )
        self.assertTrue(all(f["rows"] for f in report["families"].values()))

    def test_missing_cases_propagate_to_combined_inventory(self):
        import operation_data as data
        import operation_induction as induction
        import operation_joins as joins
        import operation_lists as lists
        import operation_map_scalars as map_scalars
        import operation_floats as floats
        import operation_variants as variants

        def without(module, key):
            return mock.patch.object(
                module, "CASES", tuple(r for r in module.CASES if r.key != key)
            )

        with (
            without(data, "core.string.slice"),
            without(induction, "scalar:reset"),
            without(joins, "tuple-fault"),
            without(lists, lists.SORT),
            without(map_scalars, "binary:+:i64"),
            without(floats, floats.CASES[0].key),
            mock.patch.object(variants, "REPRESENTATIVES", {"missing"}),
            tempfile.TemporaryDirectory() as work,
        ):
            runner = Path(work) / "operation_unregistered.py"
            runner.write_text("raise AssertionError", encoding="utf-8")
            report = coverage.all_inventories(runner_directory=Path(work))
        self.assertEqual(report["status"], "incomplete")
        problems = {(p["family"], p["kind"]) for p in report["problems"]}
        self.assertLessEqual(
            {
                ("data", "missing_row"),
                ("induction", "inventory"),
                ("joins", "inventory"),
                ("lists", "inventory"),
                ("map_scalars", "inventory"),
                ("floats", "missing_row"),
                ("variants", "missing_representative"),
                ("registry", "unclassified"),
            },
            problems,
        )

    def test_missing_and_stale_rows_fail(self):
        forms = [f for f in ops.FORMS if f.key != "binary:%:u8"]
        self.assertEqual(
            self.problems(forms=forms), {("missing_row", "binary:%:u8")}
        )

        def without_remainder(nodes, root, **options):
            body = nodes[root]["body"]
            if body.get("op") == "%" and body["type_id"] == "u8":
                raise ValueError("removed")
            return call_terms.lower(nodes, root, **options)

        self.assertEqual(
            self.problems(lower=without_remainder),
            {
                ("unexplained_rejection", "binary:%:u8"),
                ("stale_row", "binary:%:u8"),
            },
        )

    def test_new_encodings_need_rows(self):
        def widened(nodes, root, **options):
            body = nodes[root]["body"]
            shape = body["kind"], body.get("op"), body["type_id"]
            if shape == ("binary", "^", "i64"):
                return None
            return call_terms.lower(nodes, root, **options)

        self.assertEqual(
            self.problems(lower=widened), {("missing_row", "binary:^:i64")}
        )
        modules = ops.sources()
        modules["body_terms"] += (
            '\ndef added(e, op):\n    k = e.get("kind")\n'
            '    return op == "**" or k == "ternary"\n'
        )
        found = self.problems(modules=modules)
        self.assertIn(("unclassified_kind", "ternary"), found)
        self.assertIn(("unexplained_rejection", "binary:**:i64"), found)
        encoders = ops.encoder_modules() | {"new_terms"}
        self.assertEqual(
            self.problems(encoders=encoders), {("unclassified_encoder", "new_terms")}
        )


@unittest.skipUnless(HAS_Z3, "local z3-solver required")
class Offline(unittest.TestCase):
    def test_operand_rows_match_the_replay_evaluator(self):
        for form in ops.FORMS:
            if form.name != "params":
                continue
            nodes = ops.accepted(form.key, call_terms.lower)
            for values in form.cases:
                with self.subTest(form=form.id, values=values):
                    self.assertEqual(compare(nodes, values), [])

    def test_wrong_encodings_are_found(self):
        nodes = ops.accepted("binary:/:i64", call_terms.lower)
        self.assertEqual(compare(nodes, (-7, 3), UnsignedDivision), ["value"])
        self.assertIn("kind", compare(nodes, (7, 0), TotalDivision))

    def test_unknown_and_timeout_stay_distinct(self):
        nodes = ops.accepted("binary:+:i64", call_terms.lower)
        for reason, status in (("timeout", "timeout"), ("incomplete", "unknown")):
            with (
                mock.patch.object(z3.Solver, "check", return_value=z3.unknown),
                mock.patch.object(z3.Solver, "reason_unknown", return_value=reason),
                self.assertRaises(coverage.Inconclusive) as caught,
            ):
                coverage.predict(nodes, "probe", (1, 2))
            self.assertEqual(caught.exception.status, status)
        nodes["probe"]["body"]["op"] = "**"
        with self.assertRaises(coverage.Unsupported):
            coverage.predict(nodes, "probe", (1, 2))

    def test_minimizer_keeps_a_disagreement_within_budget(self):
        form = coverage.FORMS["binary:/:i64/params"]

        def probe(values):
            bad = values[0] <= -5 and values[1] > 1
            return {"status": "disagreement" if bad else "agreed"}

        values, used = coverage.minimize(form, (-700, 30), probe, 64)
        self.assertEqual(values, (-5, 2))
        self.assertLessEqual(used, 64)
        self.assertEqual(coverage.minimize(form, (-700, 30), probe, 0)[1], 0)

    def test_backend_statuses_are_exact(self):
        arithmetic = ("semaprax.status.v1 semaprax.arithmetic.v1 6\n"
                      "SEMAPRAX checked arithmetic failure: invalid remainder\n")
        conversion = "semaprax.status.v1 semaprax.convert.v1 1\nSEMAPRAX operation failure: semaprax.convert.v1/1 (range)\n"
        contract = "semaprax.status.v1 semaprax.contract.v1 2\nSEMAPRAX contract failure\n  contract: ensures x in f\n  arguments: x=1\n"
        for code, out, err, expected in (
            (0, "-5\n", "", {"kind": "returned", "value": -5}),
            (71, "", arithmetic, backends.failed("semaprax.arithmetic.v1", 6)),
            (73, "", conversion, backends.failed("semaprax.convert.v1", 1)),
            (70, "", contract, backends.failed("semaprax.contract.v1", 2)),
            (0, "5\n", "unexpected", {"kind": "malformed"}),
            (71, "unexpected", arithmetic, {"kind": "malformed"}),
            (71, "", "unexpected\n" + arithmetic, {"kind": "malformed"}),
            (71, "", arithmetic.split("\n", 1)[1], {"kind": "malformed"}),
            (71, "", arithmetic.replace(" 6", " 4"), {"kind": "malformed"}),
            (71, "", arithmetic.replace(" 6", " 06"), {"kind": "malformed"}),
            (71, "", arithmetic * 2, {"kind": "malformed"}),
            (73, "", arithmetic, {"kind": "malformed"}),
            (73, "", conversion.replace("/1", "/2"), {"kind": "malformed"}),
            (72, "", arithmetic, {"kind": "malformed"}),
            (-11, "", arithmetic, {"kind": "malformed"}),
            (-11, "", "", {"kind": "malformed"}),
        ):
            self.assertEqual(backends.native(code, out, err), expected)
        self.assertEqual(
            backends.wasm(0, "failed semaprax.convert.v1 1\n", ""),
            backends.failed("semaprax.convert.v1", 1),
        )
        self.assertEqual(backends.wasm(1, "", "trap"), {"kind": "malformed"})
        self.assertEqual(backends.wasm(0, "returned 1\n", "trap"), {"kind": "malformed"})
        self.assertEqual(backends.wasm(0, "returned\n1\n", ""), {"kind": "malformed"})

    def test_interpreter_exit_must_match_trace(self):
        from types import SimpleNamespace
        entry = SimpleNamespace(case="probe.entry", target="probe.target")
        compiler = SimpleNamespace(compiler=Path("/fixture"))
        for code, kind in ((1, "returned"), (0, "failed")):
            wire = json.dumps(dict(
                schema="semaprax.contract-trace.v1",
                source=coverage.regression.framed(b"semaprax.interpret.source.v1", b"fixture"),
                revision="pin", function=entry.case, dropped=0, events=[], outcome=dict(kind=kind),
            )).encode()
            with mock.patch.object(coverage.regression, "run", return_value=(code, wire)):
                with self.assertRaises(coverage.Inconclusive) as refused:
                    coverage.Checker._trace(compiler, None, b"fixture", "pin", entry)
                self.assertEqual(refused.exception.status, "malformed")


@unittest.skipUnless(
    HAS_Z3 and SPX and Path(SPX).is_absolute(), "absolute SPX and z3-solver required"
)
class Live(unittest.TestCase):
    def test_status_profile_refuses_incompatible_builds_before_publication(self):
        with tempfile.TemporaryDirectory(prefix="operation-profile-") as directory:
            work = Path(directory)
            (work / "probe.spx").write_text(
                'module ops;\npermit { process.stdout.write }\n'
                '@id("app.main") fn main() -> i64 { 1 }\n',
                encoding="utf-8",
            )
            for flags, message in (
                (["--target", "web"], "native-status-v1 requires"),
                (["--target", "native", "--dev"], "--dev requires"),
                (["--target", "native"], "without permits"),
            ):
                result = subprocess.run(
                    [SPX, "build", "probe.spx", "--profile", "native-status-v1",
                     "-o", "out", *flags],
                    cwd=work, capture_output=True, text=True, timeout=30,
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)
                self.assertFalse((work / "out").exists())

    def test_every_row_and_branch_agrees_with_the_interpreter(self):
        report = coverage.run(coverage.Checker(SPX))
        detail = {
            key: report[key]
            for key in (
                "totals",
                "outcome_gaps",
                "unreached_branches",
                "disagreements",
                "incomplete",
            )
        }
        self.assertEqual(report["status"], "agreed", json.dumps(detail)[:6000])

    def test_wrong_encoding_is_reduced_and_replayed(self):
        checker = coverage.Checker(SPX, lowerer=UnsignedDivision)
        report = coverage.run(checker, ["binary:/:i64/params"])
        self.assertEqual(report["status"], "disagreement")
        for row in report["disagreements"]:
            self.assertIn("solver.value", row["differences"])
            self.assertLessEqual(
                sum(map(abs, row["values"])), sum(map(abs, row["original_values"]))
            )
        self.assertEqual(coverage.replay(checker, report)["status"], "disagreement")
        with tempfile.TemporaryDirectory(prefix="operation-replay-") as directory:
            path = Path(directory) / "report.json"
            path.write_text(json.dumps(report))
            fixed = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    coverage.__file__,
                    "--compiler",
                    SPX,
                    "--replay",
                    str(path),
                ],
                capture_output=True,
                timeout=600,
            )
        self.assertEqual(fixed.returncode, 0, fixed.stderr)
        self.assertEqual(json.loads(fixed.stdout)["status"], "agreed")

    def test_refused_source_is_rejected(self):
        form = ops.Form("binary:+:i64", "bad", ("i64",), "i64", "$0 +", ((1,),))
        rows = coverage.Checker(SPX).form(form)
        self.assertEqual([row["status"] for row in rows], ["rejected"])

    @unittest.skipUnless(
        Path(CLANG).is_absolute() and Path(NODE).is_absolute(),
        "absolute CLANG and NODE required",
    )
    def test_numeric_status_distinguishes_signed_faults(self):
        checker = coverage.Checker(SPX, hosts={"native": CLANG, "wasm": NODE})
        cases = []
        for width in ("i32", "i64"):
            lo = ops.RANGES[width][0]
            for op, zero in (("/", 4), ("%", 6)):
                form = coverage.FORMS[f"binary:{op}:{width}/params"]
                cases.append((form, [((lo, 0), zero), ((lo, -1), zero + 1), ((7, 3), None)]))
        cases.append((coverage.FORMS["if:i64/lazy"], [((False, 0), None)]))
        for form, probes in cases:
            rows = checker.form(form, [values for values, _ in probes])
            self.assertEqual(len(rows), len(probes))
            for row, (values, number) in zip(rows, probes):
                with self.subTest(form=form.id, values=values):
                    self.assertEqual(row["status"], "agreed", row)
                    observed = row["interpreter"]
                    if number is None:
                        self.assertEqual(observed["kind"], "returned")
                    else:
                        status = observed["status"]
                        self.assertEqual((status["domain_id"], status["code"]),
                                         ("semaprax.arithmetic.v1", number))
                    for lane in checker.hosts:
                        result = checker.single(lane, form, values, observed)
                        self.assertEqual(result["status"], "agreed", result)

    @unittest.skipUnless(
        Path(CLANG).is_absolute() and Path(NODE).is_absolute(),
        "absolute CLANG and NODE required",
    )
    def test_representatives_agree_on_native_and_wasm(self):
        checker = coverage.Checker(SPX, hosts={"native": CLANG, "wasm": NODE})
        report = coverage.run(
            checker,
            ["binary:/:i64/params", "binary:<:usize", "core.num.u8_from_i64"],
        )
        self.assertEqual(
            report["status"],
            "selection_agreed",
            json.dumps([report["disagreements"], report["incomplete"]])[:6000],
        )
        for key in ("binary:/:i64", "binary:<:usize"):
            for lane in ("native", "wasm"):
                self.assertGreater(report["coverage"][key][lane]["agreed"], 0)


if __name__ == "__main__":
    unittest.main()
