"""Field, guard and replay checks on the compiler's structured projection."""

from copy import deepcopy
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import linked_review as cli

flow = cli.structures
review = cli.review
ADAPTER = os.environ.get("SPX_LINKED_HIR")
SCRATCH = os.environ.get("SEMAPRAX_AUDIT_SCRATCH")
SOURCE = (
    Path(__file__).resolve().parents[2]
    / "benchmarks/cross-language-v1/ailang/ifc/structured.spx"
)
PRIVATE = {"field": "ifc.pair.private_value"}
VISIBLE = {"field": "ifc.pair.visible"}
TAG = {"tag": True}
LEFT = {"case": "ifc.choice.both", "field": "ifc.choice.both.left"}
RIGHT = {"case": "ifc.choice.both", "field": "ifc.choice.both.right"}


def arg(name, index=0, **selector):
    return dict(kind="argument", function="ifc." + name, index=index, **selector)


def question(root, *sources, sink=None):
    return dict(
        schema="semaprax.linked-policy.v2",
        root="ifc." + root,
        sources=[{"index": 0, **s} for s in (sources or ({},))],
        sink={"kind": "return", **(sink or {})},
    )


def packet(*questions):
    return review.encode(
        dict(schema="semaprax.linked-batch-policy.v2", policies=list(questions))
    )


class Shapes(unittest.TestCase):
    def test_inventory(self):
        for row in [
            dict(kind="record", fields=["a", "a"]),
            dict(kind="variant", cases={}),
            dict(kind="record", fields=[str(i) for i in range(65)]),
            dict(kind="variant", cases={"a": ["b"], "c": ["b"]}),
        ]:
            with self.subTest(row=row), self.assertRaises(ValueError):
                flow.inventory({"type": row})

    def test_aggregate_is_never_an_empty_scalar(self):
        empty = flow.Value({})
        aggregate = flow.Aggregate("r", {"a": empty}, frozenset(), empty)
        for op in (flow.join, flow.control, flow.scalar):
            with self.assertRaises(ValueError):
                op(aggregate)


@unittest.skipUnless(
    ADAPTER and SCRATCH, "supply SPX_LINKED_HIR and SEMAPRAX_AUDIT_SCRATCH"
)
class Live(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.adapter = Path(ADAPTER)
        cls.scratch = Path(SCRATCH)
        cls.subject = cli.checked(cls.adapter, SOURCE, cls.scratch, structured=True)

    def report(self, *args, **kwargs):
        return cli.evaluate(self.subject, review.encode(question(*args, **kwargs)))

    def check(self, expected, *args, visits=1, **kwargs):
        result = self.report(*args, **kwargs)
        self.assertEqual(cli.counts(result), expected)
        self.assertEqual(result["boundaries"], visits)
        self.assertEqual(result["decision"], "deny" if expected else "no_violation")
        return result

    def test_projection_and_replayable_identity(self):
        for field, target in [
            (PRIVATE, "root_pair_private"),
            (VISIBLE, "root_pair_visible"),
        ]:
            result = self.check(
                [[1, "data", 1]],
                target,
                VISIBLE if field == PRIVATE else PRIVATE,
                field,
            )
            self.assertEqual(result["policy"]["sources"][1]["field"], field["field"])
        self.check([], "root_pair_visible", PRIVATE)
        self.check([[0, "data", 1]], "root_pair_swap")
        self.check([[1, "data", 1]], "root_twice", {}, dict(index=1))
        r = self.check(
            [[0, "data", 1], [1, "data", 1]],
            "root_twice",
            {},
            dict(index=1),
            sink=arg("project_visible", **VISIBLE),
            visits=2,
        )
        self.assertEqual([x["source"] for x in r["findings"]], [1, 0])

    def test_whole_value_boundary_refuses(self):
        for root, selector in [("pair_forward", PRIVATE), ("choice_forward", TAG)]:
            with self.assertRaises(ValueError):
                self.report(root, selector)

    def test_visit_requirement(self):
        gate = arg("gate", require_visit=True)
        self.check([], "root_after", LEFT, sink=gate)
        self.check([[0, "control", 1]], "root_guard", LEFT, sink=gate)
        self.check(
            [], "root_known_empty", sink=arg("gate", require_visit=False), visits=0
        )
        for root, sink in (
            ("root_known_empty", gate),
            ("root_copy", gate),
            (
                "probe_variant_clean_tag",
                arg("choice_forward", require_visit=True, **LEFT),
            ),
        ):
            with self.assertRaisesRegex(ValueError, "not visited"):
                self.report(root, sink=sink)
        with self.assertRaisesRegex(ValueError, "not visited"):
            cli.evaluate(
                self.subject,
                packet(
                    question("root_guard", LEFT, sink=gate),
                    question("root_known_empty", sink=gate),
                ),
            )
        for flag in (1, "true", None):
            with self.assertRaisesRegex(ValueError, "visit requirement"):
                self.report("root_known_empty", sink=arg("gate", require_visit=flag))

    def test_present_call_with_absent_payload(self):
        with tempfile.TemporaryDirectory(dir=self.scratch) as dest:
            path = Path(dest) / "test.spx"
            path.write_text(
                SOURCE.read_text()
                + '\n@id("ifc.empty") fn empty(x:i64)->Choice { choice_forward(Choice::Empty {}) }\n'
            )
            subject = cli.checked(self.adapter, path, self.scratch, structured=True)
            for kind in (arg("choice_forward", **LEFT), LEFT):
                raw = review.encode(question("empty", sink=kind))
                result = cli.evaluate(subject, raw)
                self.assertEqual(len(result["calls"]), 1)
                self.assertEqual(result["boundaries"], 0)
                with self.assertRaisesRegex(ValueError, "not visited"):
                    cli.evaluate(
                        subject,
                        review.encode(
                            question("empty", sink=kind | {"require_visit": True})
                        ),
                    )

    def test_invariant_refuses_and_scalar_match_tracks_control(self):
        source = SOURCE.read_text()
        with tempfile.TemporaryDirectory(dir=self.scratch) as dest:
            path = Path(dest) / "test.spx"
            path.write_text(
                source.replace(
                    "    visible: i64,\n}",
                    "    visible: i64,\n}\n    requires visible >= 0",
                    1,
                )
            )
            checked = cli.checked(self.adapter, path, self.scratch, structured=True)
            self.assertNotIn("ifc.pair", checked[0]["types"])
            with self.assertRaisesRegex(ValueError, "unsupported function"):
                cli.evaluate(
                    checked, review.encode(question("root_pair_visible", PRIVATE))
                )
            path.write_text(
                source
                + '\n@id("ifc.scalar_match") fn scalar_match(x:i64)->i64 { match x { 0 => 1, _ => 2, } }\n'
            )
            checked = cli.checked(self.adapter, path, self.scratch, structured=True)
            policy = review.encode(question("scalar_match"))
            self.assertEqual(
                cli.counts(cli.evaluate(checked, policy)), [[0, "control", 1]]
            )
            body = next(
                f["body"]
                for f in checked[0]["functions"]
                if f["id"] == "ifc.scalar_match"
            )
            body["tail"]["kind"] = "unsupported"
            with self.assertRaisesRegex(ValueError, "unsupported expression"):
                cli.evaluate(checked, policy)

    def test_project_and_callback_paths_share_v2_policy(self):
        cases = SOURCE.parent / "linked-cases"
        for path, root in (
            (cases / "project/semaprax.toml", "linked.root_first"),
            (cases / "callbacks.spx", "callbacks.root_returned"),
        ):
            checked = cli.checked(self.adapter, path, self.scratch, structured=True)
            result = cli.evaluate(checked, review.encode(question(root)))
            self.assertEqual(cli.counts(result), [[0, "data", 1]])
            if path.name == "semaprax.toml":
                self.assertIn("ifc.linked.leaf", result["modules"].values())
            else:
                self.assertIn("invoke", [r["kind"] for r in result["calls"]])

    def test_update_preserves_siblings_and_evaluation(self):
        self.check([], "root_overwrite")
        self.check([[0, "data", 1]], "root_copy")
        self.check([], "root_preserve", PRIVATE, VISIBLE, sink=PRIVATE)
        self.check([[1, "data", 1]], "root_preserve", PRIVATE, VISIBLE, sink=VISIBLE)
        self.check([[0, "data", 1]], "root_initializer", sink=arg("gate"))
        self.check([], "root_initializer", sink=arg("record_gate", **PRIVATE))

    def test_case_identity(self):
        self.check(
            [[0, "data", 1], [1, "control", 1]],
            "choice_forward",
            LEFT,
            TAG,
            RIGHT,
            sink=LEFT,
        )
        self.check([[2, "data", 1]], "choice_forward", LEFT, RIGHT, TAG, sink=TAG)
        self.check([[1, "data", 1]], "root_choice_right", {}, dict(index=1))
        self.check([[0, "control", 1]], "root_choice_selector")
        self.check([], "root_known_empty", sink=arg("gate"), visits=0)
        self.check([], "root_fixed_tag", sink=TAG)
        self.check([[0, "control", 1]], "root_fixed_tag", sink=RIGHT)
        self.check([[0, "control", 1]], "root_tag", sink=TAG)

    def test_guards_are_case_local(self):
        for root in ("root_guard", "root_wildcard"):
            self.check(
                [[0, "control", 1], [2, "control", 1]],
                root,
                LEFT,
                RIGHT,
                TAG,
                sink=arg("gate"),
            )
        self.check([[0, "control", 1]], "root_guard", LEFT)
        self.check([[1, "control", 1]], "root_guard", LEFT, TAG, sink=arg("empty_gate"))
        self.check([], "root_after", LEFT, TAG, sink=arg("gate"))

    def test_invalid_selectors(self):
        for q in (
            question("root_pair_visible", PRIVATE, PRIVATE),
            question("root_pair_visible", dict(index=True, **PRIVATE)),
            question("root_pair_visible", LEFT),
            question("root_pair_visible", TAG),
            question("root_pair_visible", dict(field="visible")),
            question("root_pair_visible", PRIVATE, sink=VISIBLE),
            question("root_guard", dict(tag=1)),
            question("root_guard", dict(tag=False)),
            question("root_guard", LEFT | dict(case="ifc.choice.empty")),
            question("root_guard", dict(field=LEFT["field"])),
            question("root_guard", TAG, sink=arg("record_gate", **LEFT)),
            question("root_guard", TAG, sink=arg("gate", True)),
            question("root_guard", TAG, sink=arg("record_gate")),
            question("root_guard", TAG, sink=arg("missing")),
            question("root_guard", TAG, sink={"kind": "unknown"}),
        ):
            with self.subTest(q=q), self.assertRaises(ValueError):
                cli.evaluate(self.subject, review.encode(q))

    def test_incomplete_or_mutated_shape_refuses(self):
        def change(root, mutation):
            doc, header = deepcopy(self.subject)
            body = next(f["body"] for f in doc["functions"] if f["id"] == "ifc." + root)
            mutation(body)
            with self.assertRaises(ValueError):
                cli.evaluate(
                    (doc, header),
                    review.encode(
                        question(root, *([TAG] if root == "root_guard" else []))
                    ),
                )

        change("root_guard", lambda b: b["tail"]["arms"].pop())
        change("root_guard", lambda b: b["tail"]["arms"][0]["bindings"].pop())
        change("root_guard", lambda b: b["tail"]["arms"][0].update(case="foreign"))
        change(
            "root_guard",
            lambda b: b["tail"]["arms"][0]["guard"].update(kind="unsupported"),
        )
        change("root_copy", lambda b: b["statements"][0]["value"]["fields"].pop())
        change(
            "root_copy",
            lambda b: b["statements"][1]["value"]["fields"][0].update(field="foreign"),
        )

    def test_replay_and_budget(self):
        a = question("root_guard", TAG, LEFT, sink=arg("gate"))
        b = question("root_pair_visible", PRIVATE)
        raw = packet(a, b)
        report = cli.evaluate(self.subject, raw)
        full = cli.render(report)
        brief = cli.render(report, 512, full)
        decoded = review.decode(brief)
        self.assertEqual(decoded["schema"], "semaprax.linked-batch-brief.v2")
        self.assertEqual(
            decoded["questions"],
            [
                ["deny", 1, [[0, "control", 1], [1, "control", 1]]],
                ["no_violation", 1, []],
            ],
        )
        for altered in (
            packet(b, a),
            packet(a | dict(sources=list(reversed(a["sources"]))), b),
            packet(a, question("root_pair_visible", VISIBLE)),
        ):
            with self.assertRaisesRegex(ValueError, "mismatch"):
                cli.render(cli.evaluate(self.subject, altered), 512, full)
        with self.assertRaisesRegex(ValueError, "budget"):
            cli.render(report, len(brief) - 1)
        with (
            patch.object(flow, "MAX_SHAPE_WORK", 1),
            self.assertRaisesRegex(ValueError, "shape work"),
        ):
            cli.evaluate(self.subject, raw)
        with (
            patch.object(cli, "MAX_BATCH_WORK", 1),
            self.assertRaisesRegex(ValueError, "aggregate work"),
        ):
            cli.evaluate(self.subject, raw)
        with self.assertRaises(ValueError):
            cli.evaluate(
                self.subject, packet(b, a | {"schema": "semaprax.linked-policy.v1"})
            )

    def test_cli_batch_and_source_drift(self):
        with tempfile.TemporaryDirectory(dir=self.scratch) as dest:
            folder = Path(dest)
            source = folder / "test.spx"
            source.write_bytes(SOURCE.read_bytes())
            rules = folder / "rules.json"
            rules.write_bytes(
                packet(question("root_guard", LEFT), question("root_overwrite"))
            )

            def invoke(code, *extra):
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        cli.__file__,
                        "--source",
                        source,
                        "--adapter",
                        self.adapter,
                        "--scratch",
                        folder,
                        "--policy",
                        rules,
                        *extra,
                    ],
                    capture_output=True,
                    timeout=60,
                )
                self.assertEqual(proc.returncode, code, proc.stderr)
                return proc.stdout

            receipt = folder / "prior"
            receipt.write_bytes(invoke(1))
            self.assertEqual(invoke(1, "--verify", receipt), receipt.read_bytes())
            source.write_bytes(source.read_bytes() + b"\n")
            self.assertEqual(invoke(2, "--verify", receipt), b"")
            rules.write_bytes(
                packet(question("root_overwrite"), question("root_guard", VISIBLE))
            )
            self.assertEqual(invoke(2), b"")
            rules.write_bytes(review.encode(question("root_pair_visible", PRIVATE)))
            self.assertEqual(review.decode(invoke(0))["decision"], "no_violation")


if __name__ == "__main__":
    unittest.main()
