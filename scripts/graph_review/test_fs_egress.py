"""Policy, evidence and budget regressions for static egress review."""

import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fs_egress as e  # noqa: E402
import fs_flow_select  # noqa: E402
from test_capability_paths import SOURCE  # noqa: E402
from test_fs_flow import fixture  # noqa: E402

encode = e.review.encode
BINARY = e.review.digest(b"binary")
SPX = os.getenv("SPX")


def raw_policy(function="run", rules=()):
    return encode(
        dict(
            schema="semaprax.fs-egress-policy.v1", function=function, rules=list(rules)
        )
    )


def rule(source="private", sink="out", role="payload", limit=1):
    return dict(
        source=source,
        sink=sink,
        kind="data",
        role=role,
        branch=None,
        max_witnesses=limit,
    )


def side(rules=(), label="private"):
    graph, selection = fixture()
    selection["sources"] = {label: "read"}
    return e.evaluate(
        dict(
            source=b"source",
            selection=encode(selection),
            policy=raw_policy(rules=rules),
        ),
        encode(graph),
        BINARY,
        "run",
    )


class Decisions(unittest.TestCase):
    def test_swapping_two_complete_labels_fails_before_compilation(self):
        _, selection = fixture()
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            files = {k: root / k for k in e.LIMITS}
            files["source"].write_bytes(b"source")
            files["policy"].write_bytes(raw_policy())
            files["selection"].write_bytes(
                encode(dict(selection, sources={"a": "read1", "b": "read2"}))
            )
            swapped = root / "swapped"
            swapped.write_bytes(
                encode(dict(selection, sources={"b": "read1", "a": "read2"}))
            )
            with (
                patch.object(e.flow, "snapshot") as compile_graph,
                self.assertRaisesRegex(ValueError, "reassigned"),
            ):
                e.generate(root, root, "run", files, dict(files, selection=swapped))
            compile_graph.assert_not_called()

    def test_excess_and_widening_cannot_cancel(self):
        old = side()
        new = side([rule()])
        for guard in (True, False):
            doc = e.assemble("run", dict(before=old, after=new), {}, guard)
            self.assertEqual(doc["widened"], 1)
            self.assertEqual(doc["decision"], "deny" if guard else "no_violation")
            self.assertEqual(
                doc["changes"][0]["changes"], ["widened", "resolved_excess"]
            )
        denied = e.assemble("run", dict(before=new, after=old), {}, True)
        self.assertEqual(denied["reasons"], ["excess"])
        self.assertEqual(denied["changes"][0]["changes"], ["tightened", "new_excess"])

    def test_unicode_budget_preserves_whole_routes(self):
        label = "private-☁"
        old = side([], label)
        new = side([rule(label, role="path")], label)
        doc = e.assemble("run", dict(before=old, after=new), {}, True)
        wire = e.render(doc)
        brief = json.loads(e.render(doc, 4096, wire))
        self.assertEqual(brief["reasons"], ["excess", "widened"])
        self.assertEqual(brief["evidence"], e.review.digest(wire))
        self.assertEqual([r["role"] for r in brief["routes"]], ["payload", "path"])
        for n in range(3):
            expected = encode(dict(brief, routes=brief["routes"][:n], omitted=2 - n))
            self.assertEqual(e.render(doc, len(expected)), expected)
            if n:
                self.assertEqual(
                    json.loads(e.render(doc, len(expected) - 1))["omitted"], 3 - n
                )
            else:
                with self.assertRaises(ValueError):
                    e.render(doc, len(expected) - 1)
        for stale in (wire + b" ", wire[:-1], encode(brief)):
            with self.assertRaisesRegex(ValueError, "stale"):
                e.render(doc, 4096, stale)

    def test_incomplete_live_selections(self):
        graph, selection = fixture()
        for change in (
            {"sinks": {}},
            {"sinks": {"out": None}},
            {"sources": {"private": "x"}},
        ):
            with self.assertRaises(ValueError):
                e.evaluate(
                    dict(
                        source=b"source",
                        selection=encode(dict(selection, **change)),
                        policy=raw_policy(),
                    ),
                    encode(graph),
                    BINARY,
                    "run",
                )

    def test_source_change_with_unchanged_rule(self):
        old = side([rule()])
        graph, selection = fixture(direct=False)
        new = e.evaluate(
            dict(
                source=b"source",
                selection=encode(selection),
                policy=raw_policy(rules=[rule()]),
            ),
            encode(graph),
            BINARY,
            "run",
        )
        delta = e.policy.compare(old["evaluation"], new["evaluation"])
        self.assertEqual(delta[0]["changes"], ["removed", "count_decreased"])
        self.assertEqual(
            e.policy.compare(new["evaluation"], old["evaluation"])[0]["changes"],
            ["added", "count_increased"],
        )

    def test_binding_and_drift_checks(self):
        graph, selection = fixture()
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name).resolve()
            paths = {k: folder / k for k in e.LIMITS}
            for k, raw in dict(
                source=b"source", selection=encode(selection), policy=raw_policy()
            ).items():
                paths[k].write_bytes(raw)
            pins = dict(compiler=BINARY)
            with (
                patch.object(e, "pins", return_value=pins),
                patch.object(
                    e.flow, "snapshot", return_value=(encode(graph), BINARY)
                ) as get,
            ):
                e.generate(folder, folder, "run", paths, paths)
                self.assertEqual(get.call_count, 1)
                with self.assertRaises(ValueError):
                    e.generate(folder, folder, "other", paths)
                altered = folder / "altered"
                altered.write_bytes(encode(dict(selection, sinks={"out": "other"})))
                with self.assertRaisesRegex(ValueError, "reassigned"):
                    e.generate(
                        folder, folder, "run", paths, dict(paths, selection=altered)
                    )
                self.assertEqual(get.call_count, 1)

                def drift(*args):
                    paths["policy"].write_bytes(raw_policy() + b" ")
                    return encode(graph), BINARY

                get.side_effect = drift
                with self.assertRaisesRegex(ValueError, "drift"):
                    e.generate(folder, folder, "run", paths)

            with (
                patch.object(e, "pins", side_effect=[pins, dict(compiler="changed")]),
                patch.object(e.flow, "snapshot", return_value=(encode(graph), BINARY)),
            ):
                with self.assertRaisesRegex(ValueError, "drift"):
                    e.generate(folder, folder, "run", paths)

    def test_invalid_budget_and_witness_indexes(self):
        report = e.assemble("run", dict(after=side()), {}, False)
        for limit in (True, 0, e.review.MAX_REPORT + 1):
            with self.assertRaises(ValueError):
                e.render(report, limit)
        modified = copy.deepcopy(report)
        modified["sides"]["after"]["flow"]["findings"][0]["witness"] = []
        with self.assertRaises(ValueError):
            e.policy.evaluate(modified["sides"]["after"]["flow"], raw_policy())


@unittest.skipUnless(SPX, "set SPX for a checked graph")
class Live(unittest.TestCase):
    def test_complete_helper_review_replay_and_refusals(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            src, sel, policy, receipt = [
                root / x for x in ("entry.spx", "sel", "rules", "receipt")
            ]
            src.write_text(SOURCE)
            sel.write_bytes(
                fs_flow_select.generate(Path(SPX), src, "filesystem.run", root)
            )
            policy.write_bytes(raw_policy("filesystem.run"))

            def run(code, *extra):
                p = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        e.__file__,
                        "--compiler",
                        SPX,
                        "--scratch",
                        root,
                        "--source",
                        src,
                        "--selection",
                        sel,
                        "--policy",
                        policy,
                        "--function",
                        "filesystem.run",
                        *extra,
                    ],
                    capture_output=True,
                    timeout=60,
                )
                self.assertEqual(p.returncode, code, p.stderr or p.stdout[:180])
                if code == 2:
                    self.assertTrue(p.stderr)
                    self.assertFalse(p.stdout)
                else:
                    self.assertFalse(p.stderr)
                return p.stdout

            wire = run(3)
            doc = json.loads(wire)
            receipt.write_bytes(wire)
            findings = doc["sides"]["after"]["flow"]["findings"]
            self.assertEqual(
                [f["role"] for f in findings], ["payload", "payload_length"]
            )
            for f in findings:
                self.assertEqual(f["source_calls"], f["sink_calls"])
                self.assertEqual(len(f["source_calls"]), 1)
            brief = run(3, "--verify", receipt, "--max-bytes", "1024")
            self.assertEqual(json.loads(brief)["omitted"], 0)
            receipt.write_bytes(brief)
            run(2, "--verify", receipt)
            run(2, "--deny-widening")
            run(2, "--policy", policy)
            run(2, "--before", src)
            receipt.write_bytes(wire)
            policy.write_bytes(
                raw_policy(
                    "filesystem.run",
                    [
                        rule("source-0", "sink-0", r)
                        for r in ("payload", "payload_length")
                    ],
                )
            )
            run(2, "--verify", receipt)
            run(0)
            self.assertEqual(src.read_text(), SOURCE)
