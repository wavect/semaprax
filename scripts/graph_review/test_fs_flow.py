"""Bounded explicit data and control dependence controls."""

import copy
import json
import os
import subprocess
import sys
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import fs_flow
import fs_flow_delta
import fs_flow_select
import review
from test_capability_paths import SOURCE

SPX = os.getenv("SPX")


def expr(kind, ident, **fields):
    return dict(kind=kind, id=ident, **fields)


def fixture(control=False, direct=True):
    path = expr("byte_view", "path", place=dict(root="p", projections=[]))
    view = expr("byte_view", "view", place=dict(root="d", projections=[]))
    literal = expr("usize", "n", value="1")
    read = expr(
        "host_command_call",
        "read",
        operation=fs_flow.READ,
        args=[path, literal, literal],
    )
    payload = view if direct else path
    write = expr(
        "host_command_call",
        "write",
        operation=fs_flow.WRITE,
        args=[path, literal, payload, literal],
    )
    body_tail = write
    if control:
        count = expr("call", "len", callee="core.bytes.len", args=[view])
        cond = expr("binary", "cond", op="==", left=count, right=literal)
        body_tail = expr("if", "if", condition=cond, **{"then": write, "else": literal})
    body = expr(
        "block",
        "body",
        statements=[
            dict(kind="let", binding=dict(id="p"), value=expr("array_u8", "array")),
            dict(kind="let", binding=dict(id="d"), value=read),
        ],
        tail=body_tail,
    )
    function = dict(
        kind="function",
        id="run",
        persistent=True,
        params=[],
        requires_graph=[],
        ensures_graph=[],
        calls=["core.bytes.len"] if control else [],
        body=body,
    )
    revision = review.digest(b"revision")
    graph = dict(
        schema="semaprax.graph.v41",
        view=dict(kind="module"),
        revision=revision,
        nodes=[function],
        filesystem=dict(
            schema="semaprax.filesystem.v1",
            calls=[
                dict(
                    function="run",
                    expression="read",
                    operation=fs_flow.READ,
                    effect="fs.read",
                ),
                dict(
                    function="run",
                    expression="write",
                    operation=fs_flow.WRITE,
                    effect="fs.write",
                ),
            ],
        ),
    )
    selection = dict(
        schema="semaprax.fs-flow-selection.v1",
        source=review.digest(b"source"),
        revision=revision,
        function="run",
        sources={"private": "read"},
        sinks={"out": "write"},
    )
    return graph, selection


def inspect(graph, selection):
    return fs_flow.inspect(
        review.encode(graph), b"source", "sha256:compiler", review.encode(selection)
    )


class FlowControls(unittest.TestCase):
    def test_deny_policy_requires_all_sites_and_explicit_function(self):
        def policy(graph, selection, root="run"):
            return fs_flow.inspect(
                review.encode(graph),
                b"source",
                "sha256:compiler",
                review.encode(selection),
                deny_flow=root,
            )

        for ctrl, data in [(False, False), (False, True), (True, False), (True, True)]:
            graph, selection = fixture(control=ctrl, direct=data)
            report = policy(graph, selection)
            self.assertEqual(
                report["decision"], "deny" if ctrl or data else "no_witness"
            )
            self.assertEqual(report["report"], inspect(graph, selection))
            for sinks in [{}, {"out": None}, {"out": "write", "omitted": None}]:
                with self.assertRaisesRegex(ValueError, "incomplete policy inventory"):
                    policy(graph, dict(selection, sinks=sinks))
            with self.assertRaisesRegex(ValueError, "policy function mismatch"):
                policy(graph, selection, "other")
            graph["filesystem"]["calls"].append(
                dict(graph["filesystem"]["calls"][0], expression="missing-read")
            )
            with self.assertRaisesRegex(ValueError, "incomplete policy inventory"):
                policy(graph, selection)

    def test_direct_data_and_unrelated_literal(self):
        graph, selection = fixture()
        report = inspect(graph, selection)
        self.assertEqual(
            [(r["kind"], r["role"]) for r in report["findings"]], [("data", "payload")]
        )
        graph, selection = fixture(direct=False)
        self.assertEqual(inspect(graph, selection)["findings"], [])

    def test_control_is_separate_from_data(self):
        graph, selection = fixture(control=True, direct=False)
        findings = inspect(graph, selection)["findings"]
        self.assertEqual(
            [(x["kind"], x["role"], x["branch"]) for x in findings],
            [("control_site", "execution", "then")],
        )
        graph, selection = fixture(control=True, direct=True)
        self.assertEqual(
            {x["kind"] for x in inspect(graph, selection)["findings"]},
            {"data", "control_site"},
        )

    def test_control_dependent_value_is_not_direct_data(self):
        graph, selection = fixture(direct=False)
        node = graph["nodes"][0]
        write = node["body"]["tail"]
        view = expr("byte_view", "condition-view", place=dict(root="d", projections=[]))
        count = expr("call", "condition-count", callee="core.bytes.len", args=[view])
        condition = expr(
            "binary",
            "condition",
            op="==",
            left=count,
            right=expr("usize", "zero", value="0"),
        )
        write["args"][3] = expr(
            "if",
            "length-choice",
            condition=condition,
            **{
                "then": expr("usize", "one", value="1"),
                "else": expr("usize", "zero2", value="0"),
            },
        )
        node["calls"] = ["core.bytes.len"]
        findings = inspect(graph, selection)["findings"]
        self.assertEqual(
            [(x["kind"], x["role"]) for x in findings],
            [("control_value", "payload_length")],
        )

    def test_lazy_control_polarity_and_transitive_value(self):
        reports = []
        for op, branch in (("&&", "rhs_true"), ("||", "rhs_false")):
            graph, selection = fixture(control=True, direct=False)
            function = graph["nodes"][0]
            old = function["body"]["tail"]
            write = old["then"]
            rhs = expr(
                "binary",
                "rhs",
                op="==",
                left=write,
                right=expr("usize", "zero-rhs", value="0"),
            )
            function["body"]["tail"] = expr(
                "binary", "lazy", op=op, left=old["condition"], right=rhs
            )
            report = inspect(graph, selection)
            self.assertEqual(
                [(x["kind"], x["branch"]) for x in report["findings"]],
                [("control_site", branch)],
            )
            reports.append(report)
        delta = fs_flow_delta.compare(*reports)
        self.assertEqual(delta["removed"][0]["branch"], "rhs_true")
        self.assertEqual(delta["added"][0]["branch"], "rhs_false")

        graph, selection = fixture(control=True, direct=False)
        node = graph["nodes"][0]
        old = node["body"]["tail"]
        lazy = expr(
            "binary",
            "lazy",
            op="&&",
            left=old["condition"],
            right=expr("bool", "rhs", value=True),
        )
        old["then"]["args"][3] = expr(
            "if",
            "choice",
            condition=lazy,
            **{
                "then": expr("usize", "one", value="1"),
                "else": expr("usize", "zero", value="0"),
            },
        )
        node["body"]["tail"] = old["then"]
        self.assertIn(
            ("control_value", "payload_length"),
            [(x["kind"], x["role"]) for x in inspect(graph, selection)["findings"]],
        )

    def test_ordered_comparisons_and_shortest_control_witness(self):
        for op in ("<", "<=", ">", ">="):
            graph, selection = fixture(control=True, direct=False)
            graph["nodes"][0]["body"]["tail"]["condition"]["op"] = op
            self.assertEqual(
                inspect(graph, selection)["findings"][0]["kind"], "control_site"
            )
        for value in (
            {("s", "data"): ("short",), ("s", "control_value"): ("long", "path")},
            {("s", "control_value"): ("long", "path"), ("s", "data"): ("short",)},
        ):
            self.assertEqual(
                fs_flow.control_values(value), {("s", "control_value"): ("short",)}
            )

    def test_source_and_revision_drift_precede_missing_function(self):
        graph, selection = fixture()
        graph["nodes"] = []
        stale_source = copy.deepcopy(selection)
        stale_source["source"] = review.digest(b"old")
        with self.assertRaisesRegex(ValueError, "stale source selection"):
            inspect(graph, stale_source)
        stale_revision = copy.deepcopy(selection)
        stale_revision["revision"] = review.digest(b"old")
        with self.assertRaisesRegex(ValueError, "stale source selection"):
            inspect(graph, stale_revision)
        with self.assertRaisesRegex(ValueError, "unknown persistent function"):
            inspect(graph, selection)

    def test_partial_function_projection_refuses(self):
        for field in ("params", "body", "requires_graph", "ensures_graph", "calls"):
            graph, selection = fixture()
            del graph["nodes"][0][field]
            with self.subTest(field=field), self.assertRaises(ValueError):
                inspect(graph, selection)

    def test_stale_source_refuses_before_compiler_snapshot(self):
        _, selection = fixture()
        wire = review.encode(selection)
        with (
            patch.object(review, "read", side_effect=[b"changed", wire]),
            patch.object(fs_flow, "snapshot") as snapshot,
        ):
            with self.assertRaisesRegex(ValueError, "stale source selection"):
                fs_flow.generate(
                    Path("/compiler"), Path("/source"), Path("/selection"), Path("/")
                )
            snapshot.assert_not_called()
        with (
            patch.object(
                review, "read", side_effect=[b"source", b"changed", wire, wire]
            ),
            patch.object(fs_flow, "snapshot") as snapshot,
        ):
            with self.assertRaisesRegex(ValueError, "stale source selection"):
                fs_flow_delta.generate(
                    Path("/compiler"),
                    Path("/before"),
                    Path("/after"),
                    Path("/old"),
                    Path("/new"),
                    Path("/"),
                )
            snapshot.assert_not_called()

    def test_reject_stale_unknown_or_unmodelled(self):
        for mutation in (
            "revision",
            "source",
            "unknown_source",
            "unknown_sink",
            "unknown_expr",
            "short_circuit",
            "bad_fact",
        ):
            graph, selection = fixture(control=True)
            if mutation == "revision":
                selection["revision"] = review.digest(b"old")
            elif mutation == "source":
                selection["source"] = review.digest(b"old")
            elif mutation == "unknown_source":
                selection["sources"]["private"] = "missing"
            elif mutation == "unknown_sink":
                selection["sinks"]["out"] = "missing"
            elif mutation == "unknown_expr":
                graph["nodes"][0]["body"]["tail"]["kind"] = "while"
            elif mutation == "short_circuit":
                graph["nodes"][0]["body"]["tail"]["condition"]["op"] = "+"
            else:
                graph["filesystem"]["calls"].pop()
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                inspect(graph, selection)
        graph, selection = fixture()
        selection["sources"]["second"] = "read"
        with self.assertRaises(ValueError):
            inspect(graph, selection)

    def test_local_helpers_use_only_referenced_arguments_and_refuse_bad_graphs(self):
        graph, selection = fixture(control=True, direct=False)
        root = graph["nodes"][0]
        cond = root["body"]["tail"]["condition"]
        helper = dict(
            kind="function",
            id="helper",
            params=[dict(id="arg", type_id="usize", ownership_mode="value")],
            return_type_id="bool",
            effects=[],
            requires_graph=[],
            ensures_graph=[],
            calls=[],
            body=expr(
                "bool", "constant", value=True, type_id="bool", ownership_mode="value"
            ),
        )
        graph["nodes"].append(helper)
        root["calls"].append("helper")
        cond["left"].update(type_id="usize", ownership_mode="value")
        root["body"]["tail"]["condition"] = expr(
            "call",
            "helper-call",
            callee="helper",
            args=[cond["left"]],
            type_id="bool",
            ownership_mode="value",
        )
        self.assertEqual(inspect(graph, selection)["findings"], [])
        helper["body"] = expr(
            "binary",
            "comparison",
            op="==",
            left=expr("place", "argument", place=dict(root="arg", projections=[])),
            right=expr("usize", "zero", value="0"),
        )
        helper["body"].update(type_id="bool", ownership_mode="value")
        self.assertEqual(
            inspect(graph, selection)["findings"][0]["kind"], "control_site"
        )
        recursive = copy.deepcopy(graph)
        recursive["nodes"][-1].update(
            body=expr(
                "call",
                "rec",
                callee="helper",
                args=[
                    expr(
                        "usize", "v", value="0", type_id="usize", ownership_mode="value"
                    )
                ],
                type_id="bool",
                ownership_mode="value",
            ),
            calls=["helper"],
        )
        with self.assertRaisesRegex(ValueError, "recursive helper"):
            inspect(recursive, selection)
        with (
            patch.object(fs_flow, "MAX_WORK", 4),
            self.assertRaisesRegex(ValueError, "analysis limit"),
        ):
            inspect(graph, selection)
        for mutate in (
            lambda h: h.update(effects=["fs.read"]),
            lambda h: h.update(calls=["missing"]),
            lambda h: h.update(
                body=expr(
                    "call", "rec", callee="helper", args=[expr("usize", "v", value="0")]
                ),
                calls=["helper"],
            ),
            lambda h: h.update(return_type_id="bytes"),
            lambda h: h.update(body=expr("unknown", "opaque")),
        ):
            bad = copy.deepcopy(graph)
            mutate(bad["nodes"][-1])
            with self.assertRaises(ValueError):
                inspect(bad, selection)
        bad = copy.deepcopy(graph)
        bad["nodes"].append(copy.deepcopy(helper))
        with self.assertRaises(ValueError):
            inspect(bad, selection)
        bad = copy.deepcopy(graph)
        bad["filesystem"]["calls"].append(
            dict(
                function="helper",
                expression="hidden",
                operation=fs_flow.READ,
                effect="fs.read",
            )
        )
        with self.assertRaises(ValueError):
            inspect(bad, selection)

    def test_write_helper_calls_and_facts_fail_closed(self):
        graph, selection = fixture(control=True, direct=False)
        root = graph["nodes"][0]
        branch = root["body"]["tail"]
        old_write = branch["then"]
        arg = expr(
            "call",
            "read-length",
            callee="core.bytes.len",
            args=[expr("byte_view", "read-view", place=dict(root="d", projections=[]))],
            type_id="usize",
            ownership_mode="value",
        )

        def call(ident, value):
            return expr(
                "call",
                ident,
                callee="writer",
                args=[value],
                type_id="bool",
                ownership_mode="value",
            )

        literal = expr(
            "usize", "literal", value="1", type_id="usize", ownership_mode="value"
        )
        branch["then"] = expr(
            "block",
            "calls",
            statements=[
                dict(kind="let", binding=dict(id="first"), value=call("call-one", arg))
            ],
            tail=call("call-two", literal),
        )
        root["calls"].append("writer")
        old_write["args"][1] = expr(
            "place", "param-use", place=dict(root="n", projections=[])
        )
        graph["nodes"].append(
            dict(
                kind="function",
                id="writer",
                params=[dict(id="n", type_id="usize", ownership_mode="value")],
                return_type_id="bool",
                effects=["fs.write"],
                requires_graph=[],
                ensures_graph=[],
                calls=[],
                body=dict(old_write, type_id="bool", ownership_mode="value"),
            )
        )
        # Helper cannot capture the caller's path binding.
        graph["nodes"][-1]["body"]["args"][0] = expr("array_u8", "helper-path")
        graph["nodes"][-1]["body"]["args"][2] = expr("array_u8", "helper-payload")
        graph["filesystem"]["calls"][1]["function"] = "writer"
        report = inspect(graph, selection)
        self.assertTrue(
            any(
                "call-one" in f["witness"] and f["role"] == "path_length"
                for f in report["findings"]
            )
        )
        self.assertTrue(
            any(
                "call-two" in f["witness"] and f["kind"] == "control_site"
                for f in report["findings"]
            )
        )
        for mutate in (
            lambda g: g["filesystem"]["calls"].pop(),
            lambda g: g["filesystem"]["calls"][1].update(function="run"),
            lambda g: g["filesystem"]["calls"][1].update(
                operation=fs_flow.READ, effect="fs.read"
            ),
            lambda g: g["nodes"][-1].update(effects=[]),
            lambda g: g["nodes"][-1]["params"][0].update(type_id="bytes"),
        ):
            bad = copy.deepcopy(graph)
            mutate(bad)
            with self.assertRaises(ValueError):
                inspect(bad, selection)

        def policy(sel):
            return fs_flow.inspect(
                review.encode(graph),
                b"source",
                "sha256:compiler",
                review.encode(sel),
                deny_flow="run",
            )

        self.assertEqual(policy(selection)["decision"], "deny")
        missing = copy.deepcopy(selection)
        missing["sinks"] = {}
        with self.assertRaises(ValueError):
            policy(missing)

    def test_paired_explicit_labels_and_site_changes(self):
        old, selected = fixture(direct=False)
        new, selected2 = fixture(control=True, direct=True)
        before, after = inspect(old, selected), inspect(new, selected2)
        delta = fs_flow_delta.compare(before, after)
        self.assertEqual({r["kind"] for r in delta["added"]}, {"data", "control_site"})
        self.assertEqual(delta["removed"], [])
        altered = copy.deepcopy(after)
        altered["sources"] = {"another": "read"}
        with self.assertRaises(ValueError):
            fs_flow_delta.compare(before, altered)


CONTROL = """module filesystem.flow;
permit { fs.read, fs.write }
@id("filesystem.main") fn main()->i64 { 0 }
@id("filesystem.run") fn run()->bool uses { fs.read, fs.write } {
    let path=[97u8];
    let data=file_read(array_as_slice(path),1usize,8usize);
    if byte_len(bytes_as_slice(data)) == 0usize {
        file_write_new(array_as_slice(path),1usize,array_as_slice(path),1usize)==0usize
    } else { false }
}
"""


@unittest.skipUnless(SPX, "set SPX for live graph")
class RealFlow(unittest.TestCase):
    def test_live_helper_differential_policy_and_replay(self):
        helper_source = (
            CONTROL.replace(
                "byte_len(bytes_as_slice(data)) == 0usize",
                "check_len(byte_len(bytes_as_slice(data)))",
            )
            + '@id("filesystem.check") fn check_len(n:usize)->bool { empty(n) }\n@id("filesystem.empty") fn empty(n:usize)->bool { BODY }\n'
        )
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as name:
            root = Path(name).resolve()
            sources, selections = [], []
            for i, body in enumerate(("true", "n == 0usize")):
                source, selection = root / f"source{i}.spx", root / f"selection{i}.json"
                source.write_text(helper_source.replace("BODY", body))
                selection.write_bytes(
                    fs_flow_select.generate(Path(SPX), source, "filesystem.run", root)
                )
                receipt = fs_flow.generate(
                    Path(SPX), source, selection, root, deny_flow="filesystem.run"
                )
                result = json.loads(receipt)
                self.assertEqual(result["decision"], ("no_witness", "deny")[i])
                self.assertEqual(
                    receipt,
                    fs_flow.generate(
                        Path(SPX), source, selection, root, deny_flow="filesystem.run"
                    ),
                )
                sources.append(source)
                selections.append(selection)
            with self.assertRaises(ValueError):
                fs_flow.generate(
                    Path(SPX),
                    sources[1],
                    selections[0],
                    root,
                    deny_flow="filesystem.run",
                )
            delta = fs_flow_delta.generate(Path(SPX), *sources, *selections, root)
            self.assertEqual(
                delta, fs_flow_delta.generate(Path(SPX), *sources, *selections, root)
            )
            self.assertEqual(json.loads(delta)["added"][0]["kind"], "control_site")

    def test_live_write_helper_differential(self):
        template = CONTROL.replace(
            "if byte_len(bytes_as_slice(data)) == 0usize {\n        file_write_new(array_as_slice(path),1usize,array_as_slice(path),1usize)==0usize\n    } else { false }",
            "let first=writer(ARG); writer(ARG)",
        ) + (
            '@id("filesystem.writer") fn writer(n:usize)->bool uses { fs.write } { '
            "let path=[97u8]; file_write_new(array_as_slice(path),n,array_as_slice(path),1usize)==0usize }\n"
        )
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as name:
            root = Path(name).resolve()
            sources, selections = [], []
            for i, arg in enumerate(("1usize", "byte_len(bytes_as_slice(data))")):
                source, selection = root / f"write{i}.spx", root / f"write{i}.json"
                source.write_text(template.replace("ARG", arg))
                selection.write_bytes(
                    fs_flow_select.generate(Path(SPX), source, "filesystem.run", root)
                )
                result = json.loads(
                    fs_flow.generate(
                        Path(SPX), source, selection, root, deny_flow="filesystem.run"
                    )
                )
                self.assertEqual(result["decision"], ("no_witness", "deny")[i])
                if i:
                    witnesses = result["report"]["findings"]
                    self.assertTrue(any(f["role"] == "path_length" for f in witnesses))
                sources.append(source)
                selections.append(selection)
            delta = json.loads(
                fs_flow_delta.generate(Path(SPX), *sources, *selections, root)
            )
            self.assertTrue(any(row["role"] == "path_length" for row in delta["added"]))

    def test_live_policy_reports_distinct_status_and_refusal(self):
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as name:
            root = Path(name).resolve()
            source, selection, prior = (
                root / "input.spx",
                root / "selection.json",
                root / "receipt.json",
            )
            command = [
                sys.executable,
                "-I",
                "-B",
                str(Path(fs_flow.__file__).resolve()),
                "--compiler",
                SPX,
                "--source",
                source,
                "--selection",
                selection,
                "--scratch",
                root,
                "--deny-flow",
                "filesystem.run",
            ]

            def invoke(*args):
                return subprocess.run(
                    [*command, *args], capture_output=True, timeout=60
                )

            for condition, code in [
                ("true", 0),
                ("byte_len(bytes_as_slice(data)) == 0usize", 1),
            ]:
                source.write_text(
                    CONTROL.replace(
                        "byte_len(bytes_as_slice(data)) == 0usize", condition
                    )
                )
                selection.write_bytes(
                    fs_flow_select.generate(Path(SPX), source, "filesystem.run", root)
                )
                result = invoke()
                self.assertEqual(result.returncode, code, result.stderr)
                self.assertEqual(
                    json.loads(result.stdout)["decision"],
                    "deny" if code else "no_witness",
                )
            prior.write_bytes(result.stdout)
            self.assertEqual(invoke("--verify", prior).returncode, 1)
            doc = json.loads(selection.read_bytes())
            doc["sinks"] = {}
            selection.write_bytes(review.encode(doc))
            out = invoke()
            self.assertEqual(out.returncode, 2)
            self.assertEqual(out.stdout, b"")
            self.assertIn(b"incomplete policy inventory", out.stderr)

    def test_live_lazy_policy_delta_and_replay(self):
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as name:
            root = Path(name).resolve()
            before, after = root / "before.spx", root / "after.spx"
            oldsel, newsel, receipt = (
                root / "old.json",
                root / "new.json",
                root / "receipt.json",
            )
            lazy = CONTROL.replace(
                "if byte_len(bytes_as_slice(data)) == 0usize {\n        file_write_new(array_as_slice(path),1usize,array_as_slice(path),1usize)==0usize\n    } else { false }",
                "byte_len(bytes_as_slice(data)) > 0usize && (file_write_new(array_as_slice(path),1usize,array_as_slice(path),1usize)==0usize)",
            )
            before.write_text(lazy)
            after.write_text(lazy.replace(" && ", " || "))
            for source, selection in ((before, oldsel), (after, newsel)):
                selection.write_bytes(
                    fs_flow_select.generate(Path(SPX), source, "filesystem.run", root)
                )
            delta = json.loads(
                fs_flow_delta.generate(Path(SPX), before, after, oldsel, newsel, root)
            )
            self.assertEqual(
                [x["branch"] for x in delta["removed"] if x["kind"] == "control_site"],
                ["rhs_true"],
            )
            self.assertEqual(
                [x["branch"] for x in delta["added"] if x["kind"] == "control_site"],
                ["rhs_false"],
            )
            command = [
                sys.executable,
                "-I",
                "-B",
                str(Path(fs_flow.__file__).resolve()),
                "--compiler",
                SPX,
                "--source",
                str(before),
                "--selection",
                str(oldsel),
                "--scratch",
                str(root),
                "--deny-flow",
                "filesystem.run",
            ]
            denied = subprocess.run(command, capture_output=True, timeout=180)
            self.assertEqual(denied.returncode, 1, denied.stderr)
            receipt.write_bytes(denied.stdout)
            replay = subprocess.run(
                [*command, "--verify", str(receipt)], capture_output=True, timeout=180
            )
            self.assertEqual(replay.returncode, 1, replay.stderr)
            self.assertEqual(replay.stdout, denied.stdout)
            incomplete = json.loads(oldsel.read_bytes())
            incomplete["sinks"] = {}
            oldsel.write_bytes(review.encode(incomplete))
            refused = subprocess.run(command, capture_output=True, timeout=180)
            self.assertEqual(refused.returncode, 2)
            self.assertEqual(refused.stdout, b"")
            oldsel.write_bytes(
                fs_flow_select.generate(Path(SPX), before, "filesystem.run", root)
            )
            before.write_text(lazy.replace(" > 0usize", " + 0usize > 0usize"))
            with self.assertRaisesRegex(ValueError, "stale source selection"):
                fs_flow_delta.generate(Path(SPX), before, after, oldsel, newsel, root)
            oldsel.write_bytes(
                fs_flow_select.generate(Path(SPX), before, "filesystem.run", root)
            )
            with self.assertRaisesRegex(ValueError, "unsupported binary operation"):
                fs_flow_delta.generate(Path(SPX), before, after, oldsel, newsel, root)

    def test_live_direct_control_selectors_and_replay(self):
        scratch = os.getenv("TMPDIR")
        if not scratch:
            self.skipTest("set SSD TMPDIR")
        with tempfile.TemporaryDirectory(dir=scratch) as name:
            root = Path(name).resolve()
            source, selector = root / "input.spx", root / "selection.json"
            source.write_text(SOURCE)
            selector.write_bytes(
                fs_flow_select.generate(Path(SPX), source, "filesystem.leaf", root)
            )
            direct = fs_flow.generate(Path(SPX), source, selector, root)
            report = json.loads(direct)
            self.assertIn(
                ("data", "payload"),
                [(r["kind"], r["role"]) for r in report["findings"]],
            )
            self.assertEqual(
                direct, fs_flow.generate(Path(SPX), source, selector, root)
            )
            receipt = root / "receipt.json"
            receipt.write_bytes(direct)
            command = [
                sys.executable,
                "-I",
                "-B",
                str(Path(fs_flow.__file__).resolve()),
                "--compiler",
                SPX,
                "--source",
                str(source),
                "--selection",
                str(selector),
                "--scratch",
                str(root),
                "--verify",
                str(receipt),
            ]
            verified = subprocess.run(command, capture_output=True, timeout=180)
            self.assertEqual(verified.returncode, 0, verified.stderr)
            self.assertEqual(verified.stdout, direct)
            receipt.write_bytes(direct + b" ")
            stale_receipt = subprocess.run(command, capture_output=True, timeout=180)
            self.assertNotEqual(stale_receipt.returncode, 0)
            self.assertEqual(stale_receipt.stdout, b"")
            self.assertIn(b"stale receipt", stale_receipt.stderr)
            source.write_text(CONTROL)
            with self.assertRaisesRegex(ValueError, "stale source selection"):
                fs_flow.generate(Path(SPX), source, selector, root)
            selector.write_bytes(
                fs_flow_select.generate(Path(SPX), source, "filesystem.run", root)
            )
            controlled = json.loads(fs_flow.generate(Path(SPX), source, selector, root))
            self.assertIn(
                ("control_site", "execution"),
                [(r["kind"], r["role"]) for r in controlled["findings"]],
            )
            self.assertNotIn(
                ("data", "payload"),
                [(r["kind"], r["role"]) for r in controlled["findings"]],
            )

    def test_live_pair_reports_new_payload_flow(self):
        scratch = os.getenv("TMPDIR")
        if not scratch:
            self.skipTest("set SSD TMPDIR")
        with tempfile.TemporaryDirectory(dir=scratch) as name:
            root = Path(name).resolve()
            before, after = root / "before.spx", root / "after.spx"
            oldsel, newsel = root / "old.json", root / "new.json"
            before.write_text(CONTROL)
            after.write_text(
                CONTROL.replace(
                    "array_as_slice(path),1usize)==0usize",
                    "bytes_as_slice(data),byte_len(bytes_as_slice(data)))==0usize",
                )
            )
            oldsel.write_bytes(
                fs_flow_select.generate(Path(SPX), before, "filesystem.run", root)
            )
            newsel.write_bytes(
                fs_flow_select.generate(Path(SPX), after, "filesystem.run", root)
            )
            wire = fs_flow_delta.generate(
                Path(SPX), before, after, oldsel, newsel, root
            )
            report = json.loads(wire)
            self.assertIn(
                ("data", "payload"), [(r["kind"], r["role"]) for r in report["added"]]
            )
            self.assertEqual(
                wire,
                fs_flow_delta.generate(Path(SPX), before, after, oldsel, newsel, root),
            )
            newsel.write_bytes(oldsel.read_bytes())
            with self.assertRaisesRegex(ValueError, "stale source selection"):
                fs_flow_delta.generate(Path(SPX), before, after, oldsel, newsel, root)
