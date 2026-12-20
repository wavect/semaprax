"""Real backend evidence through the CLI. Requires RATTLE_LIST_SEMAPRAX=<absolute semaprax binary>.

Optional: RATTLE_LIST_CLANG (native O0/O2) and RATTLE_LIST_NODE (Core Wasm).
Skips without semaprax unless RATTLE_LIST_REQUIRE_TOOLS=1.
"""
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

import bench  # noqa: E402
import spxlist  # noqa: E402

SEMAPRAX = os.environ.get("RATTLE_LIST_SEMAPRAX")
NODE = os.environ.get("RATTLE_LIST_NODE")
CLANG = os.environ.get("RATTLE_LIST_CLANG")


def setUpModule():
    if not SEMAPRAX:
        if os.environ.get("RATTLE_LIST_REQUIRE_TOOLS") == "1":
            raise RuntimeError("RATTLE_LIST_REQUIRE_TOOLS=1 but RATTLE_LIST_SEMAPRAX is unset")
        raise unittest.SkipTest("set RATTLE_LIST_SEMAPRAX to an absolute semaprax binary")


class CompilerAdmission(unittest.TestCase):
    def test_compiler_checks_fixture_and_every_mutant(self):
        base = spxlist.check_fixture()
        sources = {"fixture": base, **{n: spxlist.mutant_source(n, base) for n in sorted(spxlist.MUTANTS)}}
        with tempfile.TemporaryDirectory() as work:
            for name, text in sources.items():
                path = pathlib.Path(work) / f"{name}.spx"
                path.write_text(text, encoding="utf-8")
                done = subprocess.run([SEMAPRAX, "check", str(path)], capture_output=True, text=True,
                                      env={"PATH": os.defpath}, timeout=300, check=False)
                self.assertEqual(done.returncode, 0, f"{name}: {done.stderr or done.stdout}")


class QuickBench(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.work = tempfile.TemporaryDirectory(prefix="rattle-list-bench-")
        cls.report = bench.run(SEMAPRAX, NODE, CLANG, pathlib.Path(cls.work.name), quick=True)

    @classmethod
    def tearDownClass(cls):
        cls.work.cleanup()

    def test_no_backend_returns_a_wrong_result(self):
        self.assertEqual(self.report["gates"]["mismatches"], [])
        self.assertTrue(self.report["gates"]["spine_bound_enforced"])

    def test_every_case_is_matched_by_at_least_one_executing_backend(self):
        for case in self.report["cases"]:
            executed = [b for b, r in case["backends"].items() if r["status"] == "returned" and r["matches_oracle"]]
            self.assertTrue(executed, f"{case['implementation']}/{case['size']}: "
                            f"{ {b: r['status'] for b, r in case['backends'].items()} }")

    def test_unrun_backends_are_named(self):
        expected = {"interpreter"} | ({"native-O0", "native-O2"} if CLANG else set()) | ({"wasm"} if NODE else set())
        self.assertEqual(set(self.report["backends_run"]), expected)
        self.assertEqual(set(self.report["backends_not_run"]), {"native-O0", "native-O2", "wasm"} - expected)

    def test_model_counts_are_linear_for_fast_and_quadratic_for_reference(self):
        self.assertTrue(self.report["gates"]["model_counts_linear_fast_quadratic_reference"])

    def test_shape_preserving_mutants_are_rejected_dynamically(self):
        mutants = self.report["mutants"]
        self.assertTrue(mutants["wrong_recursive_argument"]["static"].startswith("host_refusal:"))
        if any(r["status"] == "returned" for m in mutants.values() for r in m["cases"]):
            self.assertTrue(self.report["gates"]["mutants_rejected_dynamically"], mutants)
        else:
            self.skipTest("no backend executed the mutant programs; see report backends")


if __name__ == "__main__":
    unittest.main()
