"""Per-target effect review over real compiler Graph JSON, builds and receipts."""
from __future__ import annotations

import copy
import functools
import sys
import unittest

from boundary_review import effect_diff as ed
from boundary_review.core import ReviewRefusal, canonical
from boundary_review.hir import PROJECT_GRAPH_SCHEMAS, ProjectGraph
from boundary_review.observe import observe

from ._support import FIXTURES, TempTree, compiler, inventory

EFFECTS = FIXTURES / "effects"
ENTRIES = ["fx.main", "fx.emit", "fx.pure"]
STDOUT = "host:core.host.stdout-write"


def pair(base: str, candidate: str, entries=None) -> dict:
    return {"base": str(EFFECTS / base), "candidate": str(EFFECTS / candidate),
            "entrypoints": entries or ENTRIES}


def by_category(evidence: dict, entry: str) -> dict:
    out: dict = {}
    for change in evidence["entrypoints"][entry]["changes"]:
        out.setdefault(change["category"], []).append(change)
    return out


@functools.lru_cache(maxsize=None)
def receipt(name: str, target: str, mode: str = "pipe") -> dict:
    return observe(compiler(), EFFECTS / name, target, mode)


class ProjectGraphSchemas(unittest.TestCase):
    def graph(self, schema: str) -> ProjectGraph:
        rows = [{"id": name, "kind": "function"} for name in ("a", "b")]
        return ProjectGraph({"schema": schema, "project_revision": "r", "declarations": rows,
                             "edges": [{"caller": "a", "target": "b"}]}, b"")

    def test_known_schemas_are_read_and_another_is_refused_by_name(self) -> None:
        self.assertEqual(PROJECT_GRAPH_SCHEMAS[-1], "semaprax.project-semantic-graph.v8")
        for schema in PROJECT_GRAPH_SCHEMAS:
            self.assertEqual(self.graph(schema).reachable_functions("a"), [["a"], ["a", "b"]])
        with self.assertRaisesRegex(ReviewRefusal, "semaprax.project-semantic-graph.v9"):
            self.graph("semaprax.project-semantic-graph.v9")


class EffectChanges(unittest.TestCase):
    def test_permit_without_reachable_write(self) -> None:
        evidence = ed.review_effects(compiler(), pair("base.spx", "permit_only.spx"))
        for entry in ENTRIES:
            changes = by_category(evidence, entry)
            self.assertEqual(list(changes), ["module_permits"], entry)
            self.assertEqual(changes["module_permits"][0]["item"], "process.stdout.write")
            self.assertFalse(evidence["entrypoints"][entry]["candidate"]["reachable_operations"])

    def test_transitive_write_has_one_stable_path(self) -> None:
        evidence = ed.review_effects(compiler(), pair("permit_only.spx", "transitive_write.spx"))
        main = by_category(evidence, "fx.main")
        self.assertEqual([c["item"] for c in main["declared_effects"]], ["process.stdout.write"])
        write = [c for c in main["reachable_operations"] if c["item"] == STDOUT]
        self.assertEqual(write[0]["path"], ["fx.main", "fx.emit", "core.host.stdout-write"])
        self.assertEqual(main["output_publication"][0]["path"], write[0]["path"])
        self.assertEqual(evidence["entrypoints"]["fx.main"]["candidate"]["transcript"]["publication"],
                         "terminal-success-only")
        self.assertEqual(by_category(evidence, "fx.pure"), {}, "the pure sibling is unchanged")

    def test_checked_failure_after_staging_keeps_order_and_cleanup(self) -> None:
        evidence = ed.review_effects(compiler(), pair("transitive_write.spx", "fail_after_stage.spx"))
        main = by_category(evidence, "fx.main")
        self.assertTrue(main.get("failure_sources"), "the new checked failure is visible")
        self.assertNotIn("failure_order", main, "retained status sources keep their order")
        self.assertNotIn("output_publication", main, "staging itself did not change")
        self.assertEqual(by_category(evidence, "fx.emit"), {})
        base_emit = evidence["entrypoints"]["fx.emit"]["base"]["failure"]
        cand_emit = evidence["entrypoints"]["fx.emit"]["candidate"]["failure"]
        self.assertEqual(base_emit["cleanup_obligations"], cand_emit["cleanup_obligations"])
        self.assertEqual(ed._ordered_keys(base_emit["status_sources"]),
                         ed._ordered_keys(cand_emit["status_sources"]))

    def test_missing_provider_and_unsupported_targets_stay_visible(self) -> None:
        source = str(FIXTURES / "foreign" / "forwarder.spx")
        evidence = ed.review_effects(compiler(), {"base": source, "candidate": source,
                                                  "entrypoints": ["interop.public_add"]})
        unknown = evidence["entrypoints"]["interop.public_add"]["unknown"]["foreign"]
        self.assertEqual(unknown, [{"import": "host.add", "behavior": "unknown",
                                    "provider": "missing",
                                    "path": ["interop.public_add", "interop.add", "host.add"]}])
        for target in ("native", "wasm"):
            self.assertEqual(evidence["candidate"]["targets"][target]["status"], "refused")
        self.assertEqual(evidence["candidate"]["targets"]["interpreter"]["status"], "unevaluated")
        self.assertEqual(ed.summarize(evidence)["entrypoints"]["interop.public_add"]["unknown_foreign"], 1)


class Execution(unittest.TestCase):
    def test_semantic_failure_publishes_exact_empty_transcript(self) -> None:
        for target in ("interpreter", "native"):
            with self.subTest(target):
                first = receipt("fail_after_stage.spx", target)
                again = observe(compiler(), EFFECTS / "fail_after_stage.spx", target)
                self.assertIsNone(first["build_refusal"])
                self.assertNotEqual(first["exit"], 0)
                if target == "native":
                    self.assertEqual(first["exit"], 1, "the native probe detected a dirty failure buffer")
                self.assertEqual(first["stdout_hex"], "", "no partial transcript")
                self.assertEqual((again["exit"], again["stderr_code"], again["stdout_hex"]),
                                 (first["exit"], first["stderr_code"], ""), "sticky status")

    def test_successful_publication_and_host_flush_failure(self) -> None:
        ok = receipt("transitive_write.spx", "interpreter")
        self.assertEqual((ok["exit"], bytes.fromhex(ok["stdout_hex"])), (0, b"hi0\n"))
        broken = receipt("transitive_write.spx", "interpreter", "broken_pipe")
        self.assertNotEqual(broken["exit"], 0, "a failed physical flush is not semantic success")
        native = receipt("transitive_write.spx", "native")
        self.assertIsNone(native["build_refusal"])
        self.assertEqual(native["exit"], 0)
        self.assertEqual(bytes.fromhex(native["stdout_hex"]), b"hi")
        self.assertEqual(native["adapter"]["profile"], "stdout-transcript-v1")
        receipts = [ok, broken, native, receipt("fail_after_stage.spx", "interpreter")]
        evidence = ed.review_effects(compiler(), pair("transitive_write.spx", "fail_after_stage.spx"),
                                     receipts)
        base_exec = evidence["entrypoints"]["fx.main"]["execution"]["base"]["interpreter"]
        cand_exec = evidence["entrypoints"]["fx.main"]["execution"]["candidate"]["interpreter"]
        self.assertEqual(base_exec["transcript_creation"]["value"], "may_stage")
        self.assertEqual(base_exec["sealing_policy"]["value"], "terminal-success-only")
        self.assertTrue(base_exec["observed_outcome"]["sealed"])
        sibling = evidence["entrypoints"]["fx.pure"]["execution"]["base"]["interpreter"]
        self.assertEqual(sibling["observed_outcome"], {"tag": "unobserved"})
        self.assertTrue(base_exec["physical_flush"]["adapter_failure"])
        self.assertTrue(cand_exec["observed_outcome"]["discarded_on_failure"])
        self.assertEqual(cand_exec["physical_flush"], {"tag": "unobserved"})
        self.assertEqual(evidence["base"]["targets"]["native"]["observed"], native["digest"])

    def test_tampered_receipt_refuses(self) -> None:
        ok = copy.deepcopy(receipt("transitive_write.spx", "interpreter"))
        ok["exit"] = 7
        with self.assertRaises(ReviewRefusal) as caught:
            ed.review_effects(compiler(), pair("base.spx", "transitive_write.spx"), [ok])
        self.assertEqual(caught.exception.code, "receipt_digest_mismatch")


class NativeOnlyCommand(unittest.TestCase):
    def test_v24_command_is_native_only_with_explicit_wasm_refusal(self) -> None:
        with TempTree("stream_v24") as tree:
            tree.format_sources()
            manifest = str(tree.root / "semaprax.toml")
            before = inventory(tree.root)
            evidence = ed.review_effects(compiler(), {"base": manifest, "candidate": manifest,
                                                      "entrypoints": ["stream.command"]})
            self.assertEqual(inventory(tree.root), before, "review wrote nothing")
        targets = evidence["candidate"]["targets"]
        self.assertEqual(targets["native"]["status"], "supported")
        self.assertEqual((targets["wasm"]["status"], targets["wasm"]["code"]), ("refused", "SPX-W120"))
        self.assertEqual(targets["interpreter"]["status"], "unevaluated")
        facts = evidence["entrypoints"]["stream.command"]["candidate"]
        self.assertEqual(facts["projection"], "project_edges_only")
        self.assertIn(["stream.command", "stream.read"], facts["reachable_functions"])
        self.assertEqual(facts["not_projected"], list(ed.NOT_PROJECTED),
                         "effects the Project graph omits stay visible as unknown")
        execution = evidence["entrypoints"]["stream.command"]["execution"]["candidate"]
        self.assertEqual(execution["native"]["transcript_creation"]["value"], "not_projected")
        self.assertEqual(evidence["entrypoints"]["stream.command"]["changes"], [])


class Summary(unittest.TestCase):
    def test_summary_is_complete_bound_recomputed_and_grants_nothing(self) -> None:
        request = pair("base.spx", "transitive_write.spx")
        before = inventory(EFFECTS)
        evidence = ed.review_effects(compiler(), request)
        summary = ed.summarize(evidence)
        self.assertEqual(inventory(EFFECTS), before)
        ed.verify_summary(summary, evidence)
        self.assertEqual(summary["grants"], [])
        main = summary["entrypoints"]["fx.main"]
        self.assertEqual(main["total_changes"], len(evidence["entrypoints"]["fx.main"]["changes"]))
        self.assertEqual(sum(sum(v.values()) for v in main["counts"].values()), main["total_changes"])
        self.assertTrue(all(link["ref"].startswith("#/entrypoints/fx.main/changes/")
                            for link in main["changes"]))
        tampered = copy.deepcopy(summary)
        tampered["entrypoints"]["fx.main"]["counts"]["module_permits"]["added"] = 0
        with self.assertRaises(ReviewRefusal):
            ed.verify_summary(tampered, evidence)
        forged = copy.deepcopy(evidence)
        forged["candidate"]["targets"]["wasm"]["status"] = "supported"
        with self.assertRaises(ReviewRefusal) as caught:
            ed.summarize(forged)
        self.assertEqual(caught.exception.code, "evidence_digest_mismatch")
        self.assertEqual(ed.verify_current_effects(compiler(), request, summary)["digest"],
                         summary["digest"])

        with TempTree("effects") as tree:
            moved = {"base": str(tree.root / "base.spx"),
                     "candidate": str(tree.root / "transitive_write.spx"), "entrypoints": ENTRIES}
            moved_summary = ed.summarize(ed.review_effects(compiler(), moved))
            tree.edit("transitive_write.spx", '"hi"', '"ho"')
            with self.assertRaises(ReviewRefusal) as caught:
                ed.verify_current_effects(compiler(), moved, moved_summary)
            self.assertEqual(caught.exception.code, "stale_review")

        separate = []
        for side in ("base.spx", "transitive_write.spx"):
            separate.append(compiler().graph(EFFECTS / side)[1])
            for target in ("native", "wasm"):
                separate.append(canonical(compiler().admission(EFFECTS / side, target)))
        cost = ed.token_cost(summary, evidence, separate)
        print(f"\nboundary_review token cost: {cost}", file=sys.stderr)
        self.assertLess(cost["summary_bytes"], cost["separate_reports_bytes"])


if __name__ == "__main__":
    unittest.main()
