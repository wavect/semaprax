"""Validate the recorded shared-fold receipt without modifying its fixtures."""

import copy
import json
from pathlib import Path
import unittest
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))

import shared_fold_tokens

HERE = Path(__file__).resolve().parent
FIXTURES = HERE / "fixtures/shared-fold-v1"
RECEIPT = HERE / "evidence/shared-fold-v1.json"


class SharedFoldReceiptTests(unittest.TestCase):
    def setUp(self):
        self.report = json.loads(RECEIPT.read_bytes())

    def test_recorded_receipt_and_fixtures_validate(self):
        shared_fold_tokens.validate(self.report, FIXTURES)

    def test_delimiter_pins_bend_and_every_observation(self):
        fixtures = HERE / "fixtures/delimiter-v1"
        report = json.loads((HERE / "evidence/delimiter-v1.json").read_bytes())
        shared_fold_tokens.validate_delimiter(report, fixtures)
        for path, replacement in [
            (("bend_revision",), "0" * 40),
            (("bend_tree",), "0" * 64),
            (("bend_threads",), True),
            (("tools", "runner"), report["tools"]["emitter"]),
            (("tools", "before"), report["tools"]["emitter"]),
            (("arms", "after", "source"), report["arms"]["bend"]["source"]),
            (("answer",), "0\n"),
            (("samples",), report["samples"][:-1]),
            (("samples", 0, "stdout"), "wrong\n"),
            (("samples", 5, "arm"), report["samples"][4]["arm"]),
            (("arms", "bend", "median_ns"), 0),
        ]:
            with self.subTest(path=path), self.assertRaises(ValueError):
                changed = copy.deepcopy(report)
                target = changed
                for key in path[:-1]:
                    target = target[key]
                target[path[-1]] = replacement
                shared_fold_tokens.validate_delimiter(changed, fixtures)

    def test_scalar_count_receipt_bindings(self):
        fixtures = HERE / "fixtures/scalar-count-v1"
        report = json.loads((HERE / "evidence/scalar-count-v1.json").read_bytes())
        shared_fold_tokens.validate_counts(report, fixtures)
        for path, replacement in [
            (("bend_tree",), "0" * 64),
            (("tools", "helper"), report["tools"]["runner"]),
            (("tools", "before"), report["tools"]["emitter"]),
            (
                ("arms", "after", "translation_unit"),
                report["arms"]["before"]["translation_unit"],
            ),
            (("arms", "bend", "source"), report["arms"]["after"]["source"]),
            (("answer",), "10485760\n"),
            (("samples", 0, "stdout"), "wrong\n"),
            (("samples",), report["samples"][:-1]),
            (("arms", "after", "median_ns"), 0),
        ]:
            with self.subTest(path=path), self.assertRaises(ValueError):
                changed = copy.deepcopy(report)
                target = changed
                for key in path[:-1]:
                    target = target[key]
                target[path[-1]] = replacement
                shared_fold_tokens.validate_counts(changed, fixtures)

    def test_delimiter_interval_receipt_bindings(self):
        fixtures = HERE / "fixtures/delimiter-v1"
        report = json.loads((HERE / "evidence/delimiter-interval-v1.json").read_bytes())
        shared_fold_tokens.validate_delimiter(report, fixtures)
        for path, replacement in [
            (("schema",), "semaprax.delimiter.native.v1"),
            (("tools", "core"), report["tools"]["runner"]),
            (
                ("arms", "bend", "translation_unit"),
                report["arms"]["after"]["translation_unit"],
            ),
            (("tools", "runner"), report["tools"]["emitter"]),
            (
                ("arms", "before", "translation_unit"),
                report["arms"]["after"]["translation_unit"],
            ),
            (("arms", "after", "source"), report["arms"]["bend"]["source"]),
            (("samples", 0, "stdout"), "wrong\n"),
            (("samples",), report["samples"][:-1]),
        ]:
            with self.subTest(path=path), self.assertRaises(ValueError):
                changed = copy.deepcopy(report)
                target = changed
                for key in path[:-1]:
                    target = target[key]
                target[path[-1]] = replacement
                shared_fold_tokens.validate_delimiter(changed, fixtures)

    def test_runtime_counts_bind_both_probes_and_all_outputs(self):
        import runtime_fold

        fixtures = HERE / "fixtures/runtime-fold-v1"
        report = json.loads((HERE / "evidence/runtime-fold-v1.json").read_bytes())
        shared_fold_tokens.validate_runtime(report, fixtures)
        for path, replacement in [
            (("tools", "harness"), report["tools"]["runner"]),
            (("tools", "before"), report["tools"]["emitter"]),
            (("probes", "fixed"), report["probes"]["descending"]),
            (("samples", 0, "stdout"), "wrong\n"),
            (("arms", "bend", "median_ns"), 0),
        ]:
            with self.subTest(path=path), self.assertRaises(ValueError):
                changed = copy.deepcopy(report)
                target = changed
                for key in path[:-1]:
                    target = target[key]
                target[path[-1]] = replacement
                shared_fold_tokens.validate_runtime(changed, fixtures)
        with self.assertRaisesRegex(ValueError, "expected one shortcut"):
            runtime_fold.probe(None, None, None, b"", b"", False)

    def test_packed_orders_both_emitters_and_output(self):
        fixtures = HERE / "fixtures/packed-reads-v1"
        report = json.loads((HERE / "evidence/packed-reads-v1.json").read_bytes())
        shared_fold_tokens.validate_packed(report, fixtures)
        self.check_packed_mutations(report, fixtures)

    def test_packed_reduction_verifies_current_runner_and_both_loads(self):
        import packed_reads

        fixtures = HERE / "fixtures/packed-reads-v1"
        report = json.loads((HERE / "evidence/packed-reduction-v1.json").read_bytes())
        shared_fold_tokens.validate_packed(report, fixtures)
        self.check_packed_mutations(report, fixtures)
        old = json.loads((HERE / "evidence/packed-reads-v1.json").read_bytes())
        changed = copy.deepcopy(report)
        changed["tools"]["runner"] = old["tools"]["runner"]
        with self.assertRaises(ValueError):
            shared_fold_tokens.validate_packed(changed, fixtures)
        with self.assertRaises(ValueError):
            packed_reads.check_reduction(b"missing", b"missing")

    def check_packed_mutations(self, report, fixtures):
        for path, replacement in [
            (("comparison",), "different-loads"),
            (
                ("schema",),
                "semaprax.packed-reads.native.v1"
                if "comparison" in report
                else "semaprax.packed-reduction.native.v1",
            ),
            (("tools", "before"), report["tools"]["emitter"]),
            (("arms", "after", "source"), report["arms"]["bend"]["source"]),
            (("samples", 0, "stdout"), "wrong\n"),
            (("samples", 5, "arm"), report["samples"][4]["arm"]),
            (("arms", "before", "median_ns"), 0),
        ]:
            with self.subTest(path=path), self.assertRaises(ValueError):
                changed = copy.deepcopy(report)
                target = changed
                for key in path[:-1]:
                    target = target[key]
                target[path[-1]] = replacement
                shared_fold_tokens.validate_packed(changed, fixtures)

    def test_fixed_increment_arm_inventory_and_proof(self):
        fixtures = HERE / "fixtures/fixed-fold-v1"
        report = json.loads((HERE / "evidence/fixed-fold-v1.json").read_bytes())
        shared_fold_tokens.validate(report, fixtures)
        for key in ["increment", "offset", "scale"]:
            changed = copy.deepcopy(report)
            for proof in changed["proofs"].values():
                proof["proof"][key] = "0"
            with self.subTest(key=key), self.assertRaises(ValueError):
                shared_fold_tokens.validate(changed, fixtures)
        for name in ("old-plain.spx", "old-pair.spx"):
            changed = copy.deepcopy(report)
            changed["arms"][name]["source"]["sha256"] = "0" * 64
            with self.subTest(name=name), self.assertRaises(ValueError):
                shared_fold_tokens.validate(changed, fixtures)
        changed = copy.deepcopy(report)
        changed["samples"][-2:] = changed["samples"][-2:][::-1]
        with self.assertRaises(ValueError):
            shared_fold_tokens.validate(changed, fixtures)

    def test_sample_inventory_order_and_content_are_bound(self):
        changes = []
        missing = copy.deepcopy(self.report)
        missing["samples"].pop()
        changes.append(missing)
        duplicate = copy.deepcopy(self.report)
        duplicate["samples"].append(copy.deepcopy(duplicate["samples"][0]))
        changes.append(duplicate)
        reordered = copy.deepcopy(self.report)
        reordered["samples"][0], reordered["samples"][1] = (
            reordered["samples"][1],
            reordered["samples"][0],
        )
        changes.append(reordered)
        wrong_stdout = copy.deepcopy(self.report)
        wrong_stdout["samples"][0]["stdout"] = "wrong\n"
        changes.append(wrong_stdout)
        wrong_arm = copy.deepcopy(self.report)
        wrong_arm["samples"][0]["arm"] = "unrecorded.spx"
        changes.append(wrong_arm)
        for elapsed in (0, -1, True):
            bad = copy.deepcopy(self.report)
            bad["samples"][0]["elapsed_ns"] = elapsed
            changes.append(bad)
        bad_block = copy.deepcopy(self.report)
        bad_block["samples"][0]["block"] = True
        changes.append(bad_block)
        for index, report in enumerate(changes):
            with self.subTest(case=index), self.assertRaises(ValueError):
                shared_fold_tokens.validate(report, FIXTURES)

    def test_profiles_and_proof_bindings(self):
        for field in ("tools", "proofs", "flags", "bend_threads"):
            report = copy.deepcopy(self.report)
            del report[field]
            with self.subTest(field=field), self.assertRaises(ValueError):
                shared_fold_tokens.validate(report, FIXTURES)
        for field in ("source", "compiler"):
            report = copy.deepcopy(self.report)
            report["proofs"]["pair.spx"]["input"][field] = "sha256:" + "0" * 64
            with self.subTest(field=field), self.assertRaises(ValueError):
                shared_fold_tokens.validate(report, FIXTURES)

    def test_arm_median_and_source_identity_are_bound(self):
        arm = next(iter(self.report["arms"]))
        changes = []
        bad_median = copy.deepcopy(self.report)
        bad_median["arms"][arm]["median_ns"] += 1
        changes.append(bad_median)
        missing_arm = copy.deepcopy(self.report)
        del missing_arm["arms"][arm]
        changes.append(missing_arm)
        extra_arm = copy.deepcopy(self.report)
        extra_arm["arms"]["extra.spx"] = copy.deepcopy(extra_arm["arms"][arm])
        changes.append(extra_arm)
        bad_digest = copy.deepcopy(self.report)
        bad_digest["arms"][arm]["source"]["sha256"] = "0" * 64
        changes.append(bad_digest)
        bad_size = copy.deepcopy(self.report)
        bad_size["arms"][arm]["source"]["size"] += 1
        changes.append(bad_size)
        for index, report in enumerate(changes):
            with self.subTest(case=index), self.assertRaises(ValueError):
                shared_fold_tokens.validate(report, FIXTURES)


if __name__ == "__main__":
    unittest.main()
