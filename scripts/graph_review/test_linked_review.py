"""Synthetic refusal checks and live linked compiler regressions."""

from copy import deepcopy
import base64
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import linked_review as cli

flow = cli.flow
review = cli.review
CASES = (
    Path(__file__).resolve().parents[2]
    / "benchmarks/cross-language-v1/ailang/ifc/linked-cases"
)
ADAPTER = os.environ.get("SPX_LINKED_HIR")
SCRATCH = os.environ.get("SEMAPRAX_AUDIT_SCRATCH")
APP = "ifc.linked."
CB = "ifc.callbacks."


def policy(root, sources=(0,), target=None):
    return dict(
        schema="semaprax.linked-policy.v1",
        root=root,
        sources=list(sources),
        sink="return" if target is None else dict(function=target, index=0),
    )


def function(name, body):
    return dict(
        id=name, params=["x"], param_types=["scalar"], result="scalar", body=body
    )


X = dict(id="read", kind="place", root="x")


def call(name):
    return dict(id="site", kind="call", callee=name, args=[X])


def checked(*functions):
    return dict(
        schema="semaprax.linked-hir.v1", project=None, functions=list(functions)
    ), {}


class Validation(unittest.TestCase):
    def setUp(self):
        self.doc = checked(function("a", call("b")), function("b", X))
        self.raw = review.encode(policy("a"))

    def test_strict_policy(self):
        for changes in (
            dict(root="missing"),
            dict(schema=1),
            dict(other=1),
            dict(sources=[]),
            dict(sources=[0, 0]),
            dict(sources=[True]),
            dict(sources=[-1]),
            dict(sink=dict(function="b", index=False)),
            dict(sink=dict(function="b", index=1)),
            dict(sink=dict(function="missing", index=0)),
        ):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                cli.evaluate(self.doc, review.encode(policy("a") | changes))
        with self.assertRaisesRegex(ValueError, "duplicate"):
            cli.evaluate(self.doc, b'{"root":"a",' + self.raw[1:])

    def test_project_graph_schemas(self):
        def project(schema):
            rows = [
                dict(id=name, kind="function", identity_origin="explicit", module="m")
                for name in ("a", "b")
            ]
            doc = self.doc[0] | dict(project=dict(schema=schema, declarations=rows))
            return flow.Analysis(doc).modules

        self.assertEqual(flow.PROJECT_GRAPHS[-1], "semaprax.project-semantic-graph.v8")
        for schema in flow.PROJECT_GRAPHS:
            self.assertEqual(project(schema), dict(a="m", b="m"))
        for schema in ("semaprax.project-semantic-graph.v9", None):
            with self.assertRaisesRegex(ValueError, f"project graph .*{schema}"):
                project(schema)

    def test_batch_is_all_or_nothing(self):
        def packet(items):
            return review.encode(
                dict(schema="semaprax.linked-batch-policy.v1", policies=items)
            )

        yes = policy("a")
        no = policy("b", target="a")
        raw = packet([no, yes])
        report = cli.evaluate(self.doc, raw)
        full = cli.render(report)
        brief = review.decode(cli.render(cli.evaluate(self.doc, raw), 512, full))
        self.assertEqual(brief["decision"], "deny")
        self.assertEqual(
            brief["questions"], [["no_violation", 0, []], ["deny", 1, [[0, "data", 1]]]]
        )
        with self.assertRaisesRegex(ValueError, "mismatch"):
            cli.render(cli.evaluate(self.doc, packet([yes, no])), 512, full)
        for invalid in ([], [no, policy("missing")], [no] * 65):
            with self.assertRaises(ValueError):
                cli.evaluate(self.doc, packet(invalid))
        with (
            patch.object(cli, "MAX_BATCH_WORK", 1),
            self.assertRaisesRegex(ValueError, "aggregate work"),
        ):
            cli.evaluate(self.doc, raw)
        with (
            patch.object(review, "MAX_REPORT", 1),
            self.assertRaisesRegex(ValueError, "aggregate size"),
        ):
            cli.evaluate(self.doc, raw)

    def test_refuse_missing_cycle_unknown_and_unsupported(self):
        for body, message in [
            (call("a"), "recursive"),
            (call("c"), "unknown"),
            (dict(id="r", kind="unsupported"), "unsupported expression"),
            (X | dict(root="miss"), "unresolved value"),
            (
                dict(kind="invoke", callable=X, id="inv", args=[X]),
                "unresolved callback",
            ),
        ]:
            with self.subTest(body=body), self.assertRaisesRegex(ValueError, message):
                cli.evaluate(
                    checked(function("a", call("b")), function("b", body)), self.raw
                )
        with self.assertRaisesRegex(ValueError, "duplicate function"):
            cli.evaluate(checked(function("a", X), function("a", X)), self.raw)

    def test_work_bounds(self):
        for name in ("MAX_WORK", "MAX_STEPS", "MAX_DEPTH", "MAX_CALLS"):
            with (
                patch.object(flow, name, 0),
                self.assertRaisesRegex(ValueError, "limit"),
            ):
                cli.evaluate(self.doc, self.raw)
        body = dict(kind="binary", id="b", left=call("b"), right=call("b"), lazy=False)
        with (
            patch.object(flow, "MAX_CALLS", 1),
            self.assertRaisesRegex(ValueError, "expansion"),
        ):
            cli.evaluate(checked(function("a", body), function("b", X)), self.raw)

    def test_compact_never_drops_denial(self):
        report = cli.evaluate(self.doc, self.raw)
        raw = cli.render(report)
        brief = cli.render(report, 512, raw)
        self.assertEqual(cli.render(report, len(brief)), brief)
        self.assertEqual(review.decode(brief)["counts"], [[0, "data", 1]])
        self.assertEqual(
            base64.urlsafe_b64decode(review.decode(brief)["sha256"]),
            hashlib.sha256(raw).digest(),
        )
        with self.assertRaisesRegex(ValueError, "budget"):
            cli.render(report, len(brief) - 1)
        for prior in (brief, raw + b" ", raw.replace(b"deny", b"allow")):
            with self.assertRaisesRegex(ValueError, "mismatch"):
                cli.render(report, 512, prior)

    def test_untaken_alternative_is_still_checked(self):
        body = {
            "kind": "if",
            "id": "if",
            "condition": dict(kind="literal", id="c", value=True),
            "then": X,
            "else": dict(kind="unsupported", id="other"),
        }
        with self.assertRaisesRegex(ValueError, "unsupported"):
            cli.evaluate(checked(function("a", body)), self.raw)

    def test_dead_reference_is_not_a_sink(self):
        body = dict(
            kind="block",
            id="block",
            statements=[
                dict(binding="f", value=dict(kind="function", id="ref", target="b"))
            ],
            tail=X,
        )
        report = cli.evaluate(
            checked(function("a", body), function("b", X)),
            review.encode(policy("a", target="b")),
        )
        self.assertEqual(report["referenced"], ["b"])
        self.assertEqual(report["calls"], [])
        self.assertEqual(report["boundaries"], 0)

    def test_guard_does_not_spread_to_later_sink(self):
        value = {"kind": "if", "id": "if", "condition": X, "then": X, "else": X}
        body = dict(
            kind="block",
            id="block",
            statements=[dict(binding="unused", value=value)],
            tail=call("b") | dict(args=[dict(kind="literal", id="lit")]),
        )
        report = cli.evaluate(
            checked(function("a", body), function("b", X)),
            review.encode(policy("a", target="b")),
        )
        self.assertEqual(report["boundaries"], 1)
        self.assertEqual(report["findings"], [])

    def test_replay_depends_on_tool_and_policy(self):
        original = cli.render(cli.evaluate(self.doc, self.raw))
        for doc, raw in (
            (self.doc, self.raw + b" "),
            ((self.doc[0], dict(tools={"adapter": "changed"})), self.raw),
        ):
            with self.assertRaisesRegex(ValueError, "mismatch"):
                cli.render(cli.evaluate(doc, raw), prior=original)


@unittest.skipUnless(
    ADAPTER and SCRATCH, "supply SPX_LINKED_HIR and SEMAPRAX_AUDIT_SCRATCH"
)
class Live(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.adapter = Path(ADAPTER)
        cls.scratch = Path(SCRATCH)
        cls.project = cli.checked(
            cls.adapter, CASES / "project/semaprax.toml", cls.scratch
        )
        cls.module = cli.checked(cls.adapter, CASES / "callbacks.spx", cls.scratch)

    def check(self, root, sources=(0,), target=None):
        data = self.project if root.startswith(APP) else self.module
        return cli.evaluate(data, review.encode(policy(root, sources, target)))

    def test_import_identity_and_parameter_substitution(self):
        for name, expected in (("first", 0), ("second", 1), ("repeated", 0)):
            r = self.check(APP + "root_" + name, (0, 1))
            self.assertEqual([x["source"] for x in r["findings"]], [expected])
            self.assertEqual(
                set(r["modules"].values()), {APP + "app", APP + "middle", APP + "leaf"}
            )
            self.assertIn(r["calls"][-1]["site"], r["findings"][0]["path"])
        r = self.check(APP + "root_repeated", (0, 1), APP + "first")
        self.assertEqual([x["source"] for x in r["findings"]], [1, 0])
        self.assertEqual(
            [r["calls"][x["call"]]["parent"] for x in r["findings"]], [0, 2]
        )

    def test_ignored_input_and_constant_return_sink(self):
        self.assertEqual(
            self.check(APP + "root_ignored", target=APP + "gate")["decision"],
            "no_violation",
        )
        self.assertEqual(self.check(APP + "root_gate")["decision"], "no_violation")
        r = self.check(APP + "root_transitive", target=APP + "gate")
        self.assertEqual(r["findings"][0]["mode"], "data")
        self.assertEqual(
            [x["target"] for x in r["calls"]], [APP + "forward_gate", APP + "gate"]
        )

    def test_callback_identity(self):
        for name in ("alias", "returned", "gate"):
            r = self.check(CB + "root_" + name)
            self.assertEqual(
                [c["target"] for c in r["calls"] if c["kind"] == "invoke"],
                [CB + ("constant" if name == "gate" else "identity")],
            )
            self.assertNotIn(CB + "dead", r["referenced"])
            self.assertEqual(r["decision"] == "deny", name != "gate")
        self.assertEqual(
            self.check(CB + "root_gate", target=CB + "constant")["decision"], "deny"
        )

    def test_control_selection_and_conditional_entry(self):
        for name, gate in (
            ("guard", "constant"),
            ("rhs", "constant"),
            ("selected", "publish"),
            ("selected_value", "publish"),
            ("if", None),
            ("lazy", None),
        ):
            with self.subTest(name=name):
                r = self.check(CB + "root_" + name, target=CB + gate if gate else None)
                self.assertEqual([x["mode"] for x in r["findings"]], ["control"])
        r = self.check(CB + "root_choose", (0, 1))
        self.assertEqual(
            [(x["source"], x["mode"]) for x in r["findings"]],
            [(0, "control"), (1, "data")],
        )
        self.assertEqual(
            [x["target"] for x in r["calls"] if x["kind"] == "invoke"],
            [CB + "constant", CB + "identity"],
        )
        r = self.check(CB + "root_choose", target=CB + "constant")
        self.assertEqual(r["findings"][0]["mode"], "control")

    def test_malformed_provenance(self):
        doc, header = deepcopy(self.project)
        doc["project"]["declarations"] = []
        with self.assertRaisesRegex(ValueError, "provenance"):
            cli.evaluate((doc, header), review.encode(policy(APP + "root_first")))

    def test_forbid_function_parameter_as_label_and_contract_omission(self):
        with self.assertRaisesRegex(ValueError, "scalar root"):
            self.check(CB + "apply")
        with tempfile.TemporaryDirectory(dir=self.scratch) as dest:
            p = Path(dest) / "test.spx"
            text = (CASES / "callbacks.spx").read_text()
            p.write_text(
                text.replace(
                    "fn identity(value: i64) -> i64",
                    "fn identity(value: i64) -> i64\n    requires value > 0",
                    1,
                )
            )
            data = cli.checked(self.adapter, p, self.scratch)
            with self.assertRaisesRegex(ValueError, "unsupported function"):
                cli.evaluate(data, review.encode(policy(CB + "root_alias")))

    def test_cli_replay_and_provider_drift(self):
        with tempfile.TemporaryDirectory(dir=self.scratch) as dest:
            folder = Path(dest)
            project = shutil.copytree(CASES / "project", folder / "project")
            source = project / "semaprax.toml"
            rules = folder / "policy.json"
            raw = review.encode(policy(APP + "root_first"))
            rules.write_bytes(raw)
            receipt = folder / "receipt"

            def invoke(code, *extra):
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-B",
                        cli.__file__,
                        "--adapter",
                        self.adapter,
                        "--scratch",
                        folder,
                        "--source",
                        source,
                        "--policy",
                        rules,
                        *extra,
                    ],
                    capture_output=True,
                    timeout=80,
                )
                self.assertEqual(proc.returncode, code, proc.stderr)
                if code == 2:
                    self.assertFalse(proc.stdout)
                return proc.stdout

            receipt.write_bytes(invoke(1))
            self.assertEqual(invoke(1, "--verify", receipt), receipt.read_bytes())
            rules.write_bytes(raw + b" ")
            invoke(2, "--verify", receipt)
            rules.write_bytes(raw)
            leaf = project / "src/leaf.spx"
            old = leaf.read_text()
            leaf.write_text(old.replace("    left\n", "    right\n", 1))
            invoke(2, "--verify", receipt)
            self.assertEqual(
                review.decode(invoke(0, "--max-bytes", "512"))["decision"],
                "no_violation",
            )
            leaf.write_text("invalid")
            invoke(2)
            invoke(2, "--policy", rules)

    def test_snapshot_disagreement(self):
        with patch.object(
            cli, "snapshot", side_effect=[review.encode(self.project[0]), b"{}"]
        ):
            with self.assertRaisesRegex(ValueError, "project drift"):
                cli.checked(self.adapter, CASES / "project/semaprax.toml", self.scratch)


if __name__ == "__main__":
    unittest.main()
