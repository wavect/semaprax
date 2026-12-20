"""Offline controls for archived calendar evidence and live parsers."""

import copy
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import compare

HERE = Path(__file__).resolve().parent
RECEIPT = HERE / "local.json"
EMPTY = compare.sha(b"")
TASK_HASH = "sha256:5ed809040d38c594d7a6fd93308e38d6b375e70a0a5910e1517abd766445699b"


def proc(code=0, out=b"", err=b""):
    return subprocess.CompletedProcess([], code, out, err)


def solver_proc(proof, changed):
    body = {
        "file": "calendar.ail",
        "check": {"passed": True, "error_count": 0, "errors": []},
        "verify": copy.deepcopy(proof["verification"]),
    }
    return proc(int(changed), json.dumps(body).encode())


class ArchivedReceipt(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # The file is the captured live receipt, not a fabricated fixture.
        cls.doc = json.loads(RECEIPT.read_bytes())

    def test_complete_real_workload_and_oracle(self):
        self.assertEqual(self.doc["schema"], "semaprax.ailang-calendar.v1")
        self.assertTrue(compare.validate(self.doc["rows"]))
        cases = list(compare.cases())
        self.assertEqual(len(cases), 20)
        self.assertEqual(
            cases[:7],
            [
                ("leap", 1900, 0),
                ("leap", 2000, 1),
                ("leap", 2024, 1),
                ("leap", 2023, 0),
                ("days", (2, 2000), 29),
                ("days", (2, 1900), 28),
                ("days", (4, 2023), 30),
            ],
        )
        self.assertEqual(
            cases[-3:],
            [
                ("requires", (0, 1900), None),
                ("requires", (13, 2000), None),
                ("ensures", (2, 1900), None),
            ],
        )
        self.assertTrue(
            all(kind == "batch" and want == 480 for kind, _, want in cases[7:17])
        )

    def test_missing_reordered_wrong_value_and_missing_lane(self):
        rows = self.doc["rows"]
        for changed in (rows[:-1], [rows[1], rows[0], *rows[2:]]):
            with self.assertRaises(ValueError):
                compare.validate(changed)
        changed = copy.deepcopy(rows)
        changed[0]["observations"]["ailang"]["stdout_sha256"] = compare.sha(b"1\n")
        with self.assertRaises(ValueError):
            compare.validate(changed)
        changed = copy.deepcopy(rows)
        changed[0]["observations"]["wasm"]["result"]["values"] = ["1"]
        with self.assertRaises(ValueError):
            compare.validate(changed)
        changed = copy.deepcopy(rows)
        del changed[0]["observations"]["interpreter"]
        with self.assertRaises(ValueError):
            compare.validate(changed)
        changed = copy.deepcopy(rows)
        changed[-1]["observations"]["wasm"]["result"]["code"] = True
        with self.assertRaises(ValueError):
            compare.validate(changed)

    def test_solver_real_results_and_tamper(self):
        for key, changed in [("days", False), ("ensures", True)]:
            proof = self.doc["proofs"][key]
            self.assertEqual(
                compare.solver(solver_proc(proof, changed), changed)["verification"],
                proof["verification"],
            )
            for field, value in [
                ("outcome", "verified" if changed else "counterexample"),
                ("errors", 1),
                ("skipped", 1),
                ("inconclusive", 1),
                ("available", False),
            ]:
                bad = copy.deepcopy(proof)
                bad["verification"][field] = value
                with self.assertRaises(ValueError):
                    compare.solver(solver_proc(bad, changed), changed)
            bad = copy.deepcopy(proof)
            bad["verification"]["results"][0]["function"] = "fake"
            with self.assertRaises(ValueError):
                compare.solver(solver_proc(bad, changed), changed)
            bad = copy.deepcopy(proof)
            bad["verification"]["results"][0]["status"] = "unknown"
            with self.assertRaises(ValueError):
                compare.solver(solver_proc(bad, changed), changed)
            p = solver_proc(proof, changed)
            with self.assertRaises(ValueError):
                compare.solver(proc(p.returncode, p.stdout, b"error"), changed)
        wrong_model = copy.deepcopy(self.doc["proofs"]["ensures"])
        model = next(
            row
            for row in wrong_model["verification"]["results"]
            if row["function"] == "leap"
        )["model"]
        next(row for row in model if row["name"] == "y")["value"] = "400"
        with self.assertRaises(ValueError):
            compare.solver(solver_proc(wrong_model, True), True)

    def test_archived_bytecode_specific_observations(self):
        bytecode = self.doc["bytecode"]
        self.assertEqual(set(bytecode), {"contract_requested", "unchecked"})
        requested = bytecode["contract_requested"]
        self.assertEqual(
            (requested["exit"], requested["outcome"], requested["stdout_sha256"]),
            (2, "CTR004", EMPTY),
        )
        self.assertNotEqual(requested["stderr_sha256"], EMPTY)
        unchecked = bytecode["unchecked"]
        self.assertEqual(
            (
                unchecked["exit"],
                unchecked["outcome"],
                unchecked["actual"],
                unchecked["expected"],
            ),
            (0, "incorrect", 29, 28),
        )
        self.assertEqual(unchecked["stdout_sha256"], compare.sha(b"29\n"))
        self.assertEqual(unchecked["stderr_sha256"], EMPTY)


class LiveOutcomeControls(unittest.TestCase):
    def test_return_and_wasm_value_errors(self):
        self.assertEqual(
            compare.outcome("ailang", proc(0, b"29\n"), "days", 29), "returned"
        )
        for failure in (
            proc(0, b"28\n"),
            proc(1, b"29\n"),
            proc(0, b"29\n", b"warning"),
        ):
            with self.assertRaises(ValueError):
                compare.outcome("ailang", failure, "days", 29)
        good = json.dumps({"status": "returned", "values": ["29"]}).encode()
        self.assertEqual(compare.outcome("wasm", proc(0, good), "days", 29), "returned")
        with self.assertRaises(ValueError):
            compare.outcome(
                "wasm",
                proc(0, json.dumps({"status": "returned", "values": ["28"]}).encode()),
                "days",
                29,
            )

    def test_contract_failure_is_not_resource_failure(self):
        good = {
            "ailang": proc(
                1,
                b"",
                b"Error: execution failed: contract violation: requires failed in days at calendar.ail:12",
            ),
            "interpreter": proc(
                1,
                b"",
                b"single-file execution failed with language status semaprax.status.v1/semaprax.contract.v1/1 expected",
            ),
            "native": proc(
                70,
                b"",
                b"SEMAPRAX contract failure\n  contract: requires failed in date.days\n",
            ),
            "wasm": proc(0, b'{"status":"contract_fail","code":1}'),
        }
        for lane, valid in good.items():
            self.assertEqual(
                compare.outcome(lane, valid, "requires", None), "requires_failed"
            )
            with self.assertRaises(ValueError):
                compare.outcome(
                    lane,
                    proc(valid.returncode, b"", b"resource limit exceeded"),
                    "requires",
                    None,
                )
        wrong = proc(0, b'{"status":"contract_fail","code":2}')
        with self.assertRaises(ValueError):
            compare.outcome("wasm", wrong, "requires", None)

    def test_bytecode_failures_cannot_masquerade_as_contract_control(self):
        # Exercise compare()'s actual bytecode guards, stopping before any build.
        for requested, unchecked in [
            (proc(2, b"", b"out of memory"), proc(0, b"29\n")),
            (proc(0, b"", b"CTR004:"), proc(0, b"29\n")),
            (proc(2, b"", b"CTR004:"), proc(1, b"29\n")),
            (proc(2, b"", b"CTR004:"), proc(0, b"28\n")),
            (proc(2, b"", b"CTR004:"), proc(0, b"29\n", b"error")),
        ]:

            def fake_command(argv, work, env):
                if "--version" in argv:
                    return proc(0, b"AILANG v1.1.0\n" + compare.RELEASE.encode())
                if "ai-check" in argv:
                    return proc()
                if "--bytecode" in argv:
                    return requested if "--verify-contracts" in argv else unchecked
                raise AssertionError("unexpected command before bytecode refusal")

            with (
                tempfile.TemporaryDirectory() as work,
                patch.object(Path, "is_file", return_value=True),
                patch.object(compare, "digest", return_value=TASK_HASH),
                patch.object(
                    compare, "cases", return_value=iter([("ensures", (2, 1900), None)])
                ),
                patch.object(compare, "program", return_value=b"fixture"),
                patch.object(compare, "solver", return_value={}),
                patch.object(compare, "command", side_effect=fake_command),
            ):
                with self.assertRaises(ValueError):
                    compare.compare(
                        Path("/compiler"),
                        Path("/ailang"),
                        Path("/node"),
                        Path("/z3"),
                        Path("/upstream"),
                        Path(work),
                    )

    def test_source_controls_cannot_silently_change_anchor(self):
        for lang, path in compare.FILES.items():
            source = path.read_bytes()
            self.assertNotEqual(
                compare.program(source, lang, "ensures", (2, 1900)),
                compare.program(source, lang, "days", (2, 1900)),
            )
            with self.assertRaises(ValueError):
                compare.program(
                    source.replace(b"days(2, 1900)", b"days(3, 1900)"),
                    lang,
                    "days",
                    (2, 1900),
                )
