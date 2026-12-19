"""Focused tests for contract_review.

Offline tests read the committed compiler snapshot tests/snapshots/meaning.graph.json
(authentic `semaprax graph` output) and adversarial mutants derived from it by
editing its JSON; those mutants are labeled controls, not compiler output.
Tests needing tools skip unless SEMAPRAX_BIN and/or SEMAPRAX_SMT_Z3_PATH are
absolute paths to existing files.
"""

import copy
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import checked_eval as ce  # noqa: E402
import contract_delta  # noqa: E402
import graph_ir  # noqa: E402
import law_bank  # noqa: E402
import review  # noqa: E402
from z3_runner import Z3, parse_values  # noqa: E402

ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
SNAPSHOT = os.path.join(ROOT, "tests", "snapshots", "meaning.graph.json")
MONEY = os.path.join(ROOT, "examples", "law-packs", "money-state.spx")
FIX = os.path.join(HERE, "fixtures")
MAX = 2**63 - 1


def _tool(name):
    path = os.environ.get(name)
    return path if path and os.path.isabs(path) and os.path.isfile(path) else None


SEMAPRAX, Z3PATH = _tool("SEMAPRAX_BIN"), _tool("SEMAPRAX_SMT_Z3_PATH")
with open(SNAPSHOT, "rb") as _h:
    BASE = json.loads(_h.read())


def add_fn(graph):
    return next(n for n in graph["nodes"] if n["id"] == "math.add")


def mutant(edit):
    """Adversarial control: the authentic snapshot with one JSON edit to math.add."""
    graph = copy.deepcopy(BASE)
    edit(add_fn(graph))
    return graph


def binary(eid, op, left, right, ty="bool"):
    return {"id": eid, "type_id": ty, "ownership_mode": "value", "kind": "binary", "op": op,
            "left": copy.deepcopy(left), "right": copy.deepcopy(right)}


def parts(fn):
    req0, ens0 = fn["requires_graph"][0], fn["ensures_graph"][0]
    return {"req0": req0, "left": req0["left"], "zero": req0["right"], "result": ens0["left"], "sum": ens0["right"]}


def ge_to_gt(fn):
    fn["requires_graph"][0]["op"] = ">"


def weaken_exact(fn):
    fn["ensures_graph"][0]["op"] = ">="


def weak_lower_bound(fn):
    p = parts(fn)
    fn["ensures_graph"][0] = binary("weak", ">=", p["result"], p["left"])


def overflow_pre(fn):
    fn["requires_graph"][0]["left"] = copy.deepcopy(parts(fn)["sum"])


def lazy_pre(fn):
    p = parts(fn)
    fn["requires_graph"][0] = binary("lazy", "||", p["req0"], binary("lazy.r", ">=", p["sum"], p["zero"]))


def eager_pre(fn):
    p = parts(fn)
    fn["requires_graph"][0] = binary("eager", "||", binary("eager.l", ">=", p["sum"], p["zero"]), p["req0"])


def contradict_pre(fn):
    p = parts(fn)
    fn["requires_graph"].append(binary("contra", "<", p["left"], p["zero"]))


def reorder_pre(fn):
    fn["requires_graph"].reverse()


def load(graph, fid="math.add"):
    return graph_ir.load_function(graph, fid)


def q(report, name):
    return next(r for r in report["queries"] if r["query"] == name)


def version_then(fn):
    def runner(argv, data, timeout):
        if argv[1:] == ["--version"]:
            return 0, b"test-double, not a solver\n", b""
        return fn(argv, data, timeout)
    return runner


class LoaderAndEvaluator(unittest.TestCase):
    def test_authentic_snapshot_loads_ordered_clauses(self):
        fn = load(BASE)
        self.assertEqual([(n, t) for n, t in fn.params], [("left", "i64"), ("right", "i64")])
        names = fn.names()
        self.assertEqual([graph_ir.render(e, names) for _, e in fn.requires], ["left >= 0", "right >= 0"])
        self.assertEqual(graph_ir.render(fn.ensures[0][1], names), "result == (left + right)")
        self.assertEqual(graph_ir.render(fn.body, names), "left + right")

    def test_unsupported_and_malformed_are_explicit(self):
        main = load(BASE, "app.main")
        self.assertIsNone(main.body)
        self.assertEqual(main.body_unsupported, "call")
        with self.assertRaises(graph_ir.Unsupported) as ctx:
            load(BASE, "core.option")
        self.assertEqual(ctx.exception.reason, "function_not_found")
        other = copy.deepcopy(BASE)
        other["schema"] = "semaprax.graph.v999"
        with self.assertRaises(graph_ir.Unsupported):
            load(other)
        div = mutant(lambda fn: fn["requires_graph"][0]["left"].update(
            kind="binary", op="/", left=copy.deepcopy(parts(fn)["left"]), right=copy.deepcopy(parts(fn)["left"])))
        with self.assertRaises(graph_ir.Unsupported) as ctx:
            load(div)
        self.assertEqual(ctx.exception.reason, "division_or_remainder")

    def test_predicate_overflow_is_a_fault_not_a_rejection(self):
        fn = load(mutant(overflow_pre))
        out = ce.run_clauses(fn.requires, {"p0": MAX, "p1": 1})
        self.assertEqual(out["outcome"], "fault")
        self.assertEqual((out["clause"], out["fault"]), ("requires.0", "overflow"))
        self.assertEqual(ce.run_clauses(fn.requires, {"p0": -1, "p1": 0})["outcome"], "rejected")

    def test_skipped_failing_operand_is_not_evaluated(self):
        env = {"p0": 5, "p1": MAX}
        self.assertEqual(ce.run_clauses(load(mutant(lazy_pre)).requires, env), {"outcome": "accepted"})
        eager = ce.run_clauses(load(mutant(eager_pre)).requires, env)
        self.assertEqual(eager["outcome"], "fault")
        self.assertEqual(eager["expression"], parts(add_fn(BASE))["sum"]["id"])


class FiniteCrossCheck(unittest.TestCase):
    def test_ge_to_gt_loses_exactly_zero(self):
        report = contract_delta.analyze(load(BASE), load(mutant(ge_to_gt)), None, finite_bound=3)
        counts = report["finite_cross_check"]["counts"]
        self.assertEqual(counts["inputs.lost.rejected"], 4)  # left == 0, right in 0..3
        self.assertEqual(counts["inputs.gained.rejected"] + counts["inputs.lost.fault"], 0)
        self.assertEqual(report["status"], "inconclusive")  # no solver: never "established"
        self.assertEqual(report["domains"]["old"]["outcome"], "not_provisioned")
        self.assertTrue(all(r["outcome"] in ("not_provisioned", "unestablished_domain") for r in report["queries"]))

    def test_exact_result_weakened_to_range_counts_new_results(self):
        report = contract_delta.analyze(load(BASE), load(mutant(weaken_exact)), None, finite_bound=2)
        counts = report["finite_cross_check"]["counts"]
        self.assertEqual(counts["results.newly_allowed.rejected"], 4)
        self.assertEqual(counts["results.lost.rejected"], 0)

    def test_signature_change_is_refused(self):
        def rename(fn):
            fn["params"][0]["name"] = "lhs"
        report = contract_delta.analyze(load(BASE), load(mutant(rename)), None)
        self.assertEqual((report["status"], report["reason"]), ("unsupported", "signature_changed"))


class SolverTransport(unittest.TestCase):
    def solver(self, out, rc=0):
        return Z3(sys.executable, runner=version_then(lambda *_: (rc, out, b"")))

    def test_verdicts_stay_distinct(self):
        decls = [("p0", "i64")]
        self.assertEqual(self.solver(b"sat\n((p0 (- 5)))\n").solve("", decls), {"status": "sat", "model": {"p0": -5}})
        for out, status in ((b"unsat\n", "unsat"), (b"unknown\n", "unknown"), (b"timeout\n", "timeout"),
                            (b"sat\n((p0 (+ 1 2)))\n", "malformed"), (b"sat\n((p1 1))\n", "malformed"),
                            (b"sat\n", "malformed"), (b"garbage", "malformed"), (b"x" * (2 << 20), "capacity_exceeded")):
            self.assertEqual(self.solver(out).solve("", decls)["status"], status, out[:20])
        self.assertEqual(self.solver(b"sat\n((p0 1))\n", rc=1).solve("", decls)["status"], "crash")

    def test_wall_clock_timeout(self):
        def raise_timeout(argv, data, timeout):
            raise subprocess.TimeoutExpired(argv, timeout)
        z3 = Z3(sys.executable, runner=version_then(raise_timeout))
        self.assertEqual(z3.solve("", [("p0", "i64")]), {"status": "timeout"})

    def test_model_parser_rejects_hostile_shapes(self):
        decls = [("a", "i64"), ("b", "bool")]
        self.assertEqual(parse_values([["a", "3"], ["b", "true"]], decls), {"a": 3, "b": True})
        for item in ([["a", "3"]], [["a", "3"], ["a", "true"]], [["a", "true"], ["b", "true"]],
                     [["a", ["-", "x"]], ["b", "false"]], [["a", "3", "4"], ["b", "true"]]):
            with self.assertRaises(ValueError):
                parse_values(item, decls)

    def test_provisioning_requires_absolute_existing_path(self):
        for path in ("z3", "relative/z3", "/nonexistent/z3"):
            with self.assertRaises(ValueError):
                Z3(path)


class LawBankOffline(unittest.TestCase):
    def req(self, **over):
        req = {"schema": law_bank.REQUIREMENT_SCHEMA, "requirement_id": "add", "function": "math.add",
               "protected_clauses": ["requires.0", "requires.1", "ensures.0"],
               "approved_domain": {"left": [0, 3], "right": [0, 3]},
               "scenarios": [{"id": "add-1-2", "kind": "expected_result", "input": {"left": 1, "right": 2}, "result": 3}]}
        req.update(over)
        return req

    def by_operator(self, report):
        out = {}
        for row in report["mutants"]:
            out.setdefault(row["operator"], []).append(row)
        return out

    def test_exact_clause_kills_noop_and_keeps_commute_equivalent(self):
        report = law_bank.assess(load(BASE), self.req())
        ops = self.by_operator(report)
        self.assertEqual(ops["noop"][0]["status"], "killed")
        self.assertEqual(ops["noop"][0]["rejected_by"], ["ensures.0"])
        self.assertEqual(ops["commute"][0]["status"], "equivalent_within_enumerated_domain")
        self.assertTrue(all(r["status"] == "killed" for r in ops["identity_swap"] + ops["drop_operand"]))
        self.assertEqual(report["missing_distinctions"], [])

    def test_weak_clause_lets_noop_survive_but_independent_test_rejects_it(self):
        report = law_bank.assess(load(mutant(weak_lower_bound)), self.req())
        noop = self.by_operator(report)["noop"][0]
        self.assertEqual(noop["status"], "surviving_with_difference")
        self.assertEqual(noop["independent_tests_rejecting"], ["add-1-2"])
        self.assertEqual(noop["distinguishing_example"], "redacted")
        self.assertIn("#1011", report["missing_distinctions"][-1])

    def test_empty_domain_is_inconclusive_not_killed(self):
        report = law_bank.assess(load(BASE), self.req(approved_domain={"left": [-3, -1], "right": [0, 3]}))
        self.assertEqual(report["domain"]["status"], "empty")
        self.assertEqual(report["status"], "inconclusive")
        self.assertTrue(all(r["status"] in ("inconclusive", "invalid") for r in report["mutants"]))

    def test_solver_timeout_is_inconclusive(self):
        def raise_timeout(argv, data, timeout):
            raise subprocess.TimeoutExpired(argv, timeout)
        z3 = Z3(sys.executable, runner=version_then(raise_timeout))
        wide = self.req(approved_domain={"left": [0, 10**6], "right": [0, 10**6]})
        report = law_bank.assess(load(BASE), wide, z3)
        self.assertEqual((report["domain"]["method"], report["domain"]["solver_status"]), ("smt", "timeout"))
        self.assertTrue(all(r["status"] == "inconclusive" for r in report["mutants"]))

    def test_requirement_validation_refuses_partial_domains(self):
        with self.assertRaises(law_bank.RequirementError):
            law_bank.assess(load(BASE), self.req(approved_domain={"left": [0, 3]}))
        with self.assertRaises(law_bank.RequirementError):
            law_bank.assess(load(BASE), self.req(protected_clauses=["ensures.9"]))


class ReplayBinding(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="contract-review-test-")

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def write(self, name, data):
        path = os.path.join(self.tmp, name)
        with open(path, "wb") as handle:
            handle.write(data if isinstance(data, bytes) else json.dumps(data).encode())
        return path

    def run_cli(self, *argv):
        out = os.path.join(self.tmp, f"out{len(os.listdir(self.tmp))}.json")
        code = review.main(list(argv) + ["--output", out])
        with open(out, "rb") as handle:
            return code, handle.read()

    def test_delta_report_is_deterministic_and_fails_replay_on_tamper_or_drift(self):
        old = self.write("old.graph.json", BASE)
        new = self.write("new.graph.json", mutant(ge_to_gt))
        args = ["--function", "math.add", "--old-graph", old, "--new-graph", new, "--finite-bound", "2"]
        code, first = self.run_cli("delta", *args)
        self.assertEqual(code, 0)
        self.assertEqual(self.run_cli("delta", *args)[1], first)
        report = self.write("report.json", first)
        code, out = self.run_cli("verify-delta", *args, "--report", report)
        self.assertEqual((code, json.loads(out)["status"]), (0, "verified"))
        tampered = first.replace(b'"reveal_values":false', b'"reveal_values":true', 1)
        self.assertNotEqual(tampered, first)
        code, out = self.run_cli("verify-delta", *args, "--report", self.write("tampered.json", tampered))
        self.assertEqual((code, json.loads(out)["status"]), (4, "report_mismatch"))
        with open(new, "ab") as handle:
            handle.write(b" ")
        code, out = self.run_cli("verify-delta", *args, "--report", report)
        self.assertEqual((code, json.loads(out)["status"]), (3, "source_drift"))

    def test_law_report_binds_requirement_bytes(self):
        graph = self.write("g.json", mutant(weak_lower_bound))
        req = self.write("req.json", LawBankOffline.req(LawBankOffline()))
        args = ["--graph", graph, "--requirement", req]
        code, first = self.run_cli("laws", *args)
        self.assertEqual(code, 0)
        self.assertEqual(json.loads(first)["approval"], "not_granted")
        report = self.write("law.json", first)
        self.assertEqual(self.run_cli("verify-laws", *args, "--report", report)[0], 0)
        with open(req, "ab") as handle:
            handle.write(b"\n")
        code, out = self.run_cli("verify-laws", *args, "--report", report)
        self.assertEqual((code, json.loads(out)["status"]), (3, "source_drift"))


@unittest.skipUnless(Z3PATH, "SEMAPRAX_SMT_Z3_PATH (absolute path to z3) not set")
class SolverOnSnapshot(unittest.TestCase):
    def analyze(self, edit_old, edit_new):
        old = load(mutant(edit_old) if edit_old else BASE)
        return contract_delta.analyze(old, load(mutant(edit_new)), Z3(Z3PATH), reveal=True, finite_bound=3)

    def test_ge_to_gt_witness_is_zero_and_replayed(self):
        report = self.analyze(None, ge_to_gt)
        row = q(report, "inputs.lost.rejected")
        self.assertEqual(row["outcome"], "witness")
        self.assertEqual(row["witness"]["values"]["params"]["left"], "0")
        self.assertEqual(row["witness"]["replay"]["new_pre"]["clause"], "requires.0")
        self.assertEqual(q(report, "inputs.gained.rejected")["outcome"], "established_none")
        self.assertEqual(report["finite_cross_check"]["contradictions"], [])
        self.assertEqual(report["status"], "different")

    def test_eager_operand_order_loses_inputs_by_fault(self):
        report = self.analyze(lazy_pre, eager_pre)
        row = q(report, "inputs.lost.fault")
        self.assertEqual(row["outcome"], "witness")
        self.assertEqual(row["witness"]["replay"]["new_pre"]["fault"], "overflow")
        for name in ("inputs.gained.rejected", "inputs.gained.fault", "inputs.lost.rejected"):
            self.assertEqual(q(report, name)["outcome"], "established_none", name)

    def test_reorder_of_total_clauses_is_established_equivalent(self):
        self.assertEqual(self.analyze(None, reorder_pre)["status"], "equivalent_established")

    def test_contradictory_precondition_reports_empty_new_domain(self):
        report = self.analyze(None, contradict_pre)
        self.assertEqual(report["domains"]["new"]["domain"], "empty")
        self.assertEqual(q(report, "inputs.gained.rejected")["outcome"], "vacuous")


@unittest.skipUnless(SEMAPRAX and Z3PATH, "SEMAPRAX_BIN and SEMAPRAX_SMT_Z3_PATH must both be absolute paths")
class CompiledDelta(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.old = review.load_side(source=os.path.join(FIX, "delta_old.spx"), semaprax=SEMAPRAX)[1]
        cls.new = review.load_side(source=os.path.join(FIX, "delta_new.spx"), semaprax=SEMAPRAX)[1]

    def analyze(self, fid):
        report = contract_delta.analyze(load(self.old, fid), load(self.new, fid), Z3(Z3PATH),
                                        reveal=True, finite_bound=3)
        self.assertEqual(report["finite_cross_check"]["contradictions"], [], fid)
        return report

    def test_ge_to_gt_loses_zero(self):
        row = q(self.analyze("review.ge_to_gt"), "inputs.lost.rejected")
        self.assertEqual(row["witness"]["values"]["params"], {"x": "0"})

    def test_exact_to_range_is_a_specification_witness(self):
        report = self.analyze("review.exact_to_range")
        row = q(report, "results.newly_allowed.rejected")
        self.assertEqual((row["outcome"], row["witness"]["label"]), ("witness", "specification_witness"))
        self.assertEqual(q(report, "results.lost.rejected")["outcome"], "established_none")
        self.assertEqual(q(report, "inputs.lost.rejected")["outcome"], "established_none")

    def test_equivalent_forms(self):
        for fid in ("review.reorder_total", "review.lazy_skip"):
            self.assertEqual(self.analyze(fid)["status"], "equivalent_established", fid)

    def test_contradictory_and_disjoint_domains(self):
        contra = self.analyze("review.contradictory")
        self.assertEqual(contra["domains"]["new"]["domain"], "empty")
        disjoint = self.analyze("review.disjoint")
        self.assertEqual(disjoint["domains"]["common"]["domain"], "empty")
        self.assertEqual(q(disjoint, "results.newly_allowed.rejected")["outcome"], "vacuous")
        self.assertEqual(q(disjoint, "inputs.gained.rejected")["outcome"], "witness")

    def test_predicate_overflow_and_eager_fault(self):
        for fid in ("review.predicate_overflow", "review.eager_fault"):
            row = q(self.analyze(fid), "inputs.lost.fault")
            self.assertEqual(row["witness"]["values"]["params"], {"x": str(MAX)}, fid)

    def test_source_drift_and_report_mutation_fail_replay(self):
        tmp = tempfile.mkdtemp(prefix="contract-review-src-")
        try:
            old, new = (shutil.copy(os.path.join(FIX, n), os.path.join(tmp, n)) for n in ("delta_old.spx", "delta_new.spx"))
            args = ["--function", "review.ge_to_gt", "--old-source", old, "--new-source", new,
                    "--semaprax", SEMAPRAX, "--z3", Z3PATH]
            report = os.path.join(tmp, "report.json")
            self.assertEqual(review.main(["delta", *args, "--output", report]), 0)
            self.assertEqual(review.main(["verify-delta", *args, "--report", report, "--output", os.path.join(tmp, "v0")]), 0)
            with open(report, "rb") as handle:
                data = handle.read()
            bad = os.path.join(tmp, "bad.json")
            with open(bad, "wb") as handle:
                handle.write(data.replace(b'"status":"different"', b'"status":"equivalent_established"', 1))
            self.assertEqual(review.main(["verify-delta", *args, "--report", bad, "--output", os.path.join(tmp, "v1")]), 4)
            for side in (old, new):
                with open(side, "rb") as handle:
                    original = handle.read()
                with open(side, "ab") as handle:
                    handle.write(b"\n")
                self.assertEqual(review.main(["verify-delta", *args, "--report", report,
                                              "--output", os.path.join(tmp, "v" + os.path.basename(side))]), 3)
                with open(side, "wb") as handle:
                    handle.write(original)
                with open(side, "wb") as handle:
                    handle.write(original)
        finally:
            shutil.rmtree(tmp)


@unittest.skipUnless(SEMAPRAX, "SEMAPRAX_BIN (absolute path to the compiler) not set")
class CompiledLawBank(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with open(MONEY, "rb") as handle:
            cls.money_digest = hashlib.sha256(handle.read()).hexdigest()
        cls.exact = review.load_side(source=MONEY, semaprax=SEMAPRAX)[1]
        cls.conservation = review.load_side(source=os.path.join(FIX, "conservation_only.spx"), semaprax=SEMAPRAX)[1]

    def assess(self, graph, req_name):
        with open(os.path.join(FIX, req_name), "rb") as handle:
            req = json.loads(handle.read())
        return law_bank.assess(load(graph, req["function"]), req)

    def op(self, report, operator):
        return next(r for r in report["mutants"] if r["operator"] == operator)

    def test_conservation_only_allows_noop_and_independent_debit_rejects_it(self):
        report = self.assess(self.conservation, "transfer_conservation.json")
        noop = self.op(report, "noop")
        self.assertEqual(noop["status"], "surviving_with_difference")
        self.assertEqual(noop["independent_tests_rejecting"], ["independent-debit-3"])
        findings = {s["id"]: s["finding"] for s in report["specification"]["scenarios"]}
        self.assertEqual(findings["undesirable-noop-result"], "allowed_review_question")
        self.assertEqual(findings["overdraft-excluded"], "excluded")

    def test_exact_amount_clauses_reject_noop_and_keep_equivalent_change(self):
        report = self.assess(self.exact, "transfer_exact.json")
        self.assertEqual(self.op(report, "noop")["status"], "killed")
        self.assertEqual(self.op(report, "noop")["rejected_by"], ["ensures.0"])
        self.assertEqual(self.op(report, "commute")["status"], "equivalent_within_enumerated_domain")
        findings = {s["id"]: s["finding"] for s in report["specification"]["scenarios"]}
        self.assertEqual(findings["undesirable-noop-result"], "rejected")
        with open(MONEY, "rb") as handle:
            self.assertEqual(hashlib.sha256(handle.read()).hexdigest(), self.money_digest)

    def test_empty_domain_and_unreachable_success_branch(self):
        empty = self.assess(self.exact, "transfer_empty_domain.json")
        self.assertEqual(empty["domain"]["status"], "empty")
        attempt = self.assess(self.exact, "attempt_unreachable_success.json")
        arms = {b["arm"]: b["reachability"] for b in attempt["specification"]["branches"]}
        self.assertEqual(arms, {"then": "reachable", "else": "unreachable_in_enumerated_domain"})


if __name__ == "__main__":
    unittest.main()
