import copy
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import refinement_calls  # noqa: E402
import review  # noqa: E402
from test_call_inventory import fixture  # noqa: E402


class SnapshotTests(unittest.TestCase):
    def graph(self):
        graph, execution = fixture()
        graph["revision"] = "r"
        graph["nodes"][-1].update(requires_graph=[], ensures_graph=[])
        return graph, execution

    def capture(self, graph, root="main"):
        with patch.object(
            review, "compile_snapshot", return_value=(review.encode(graph), "binary")
        ) as compile_mock:
            result = refinement_calls.snapshot(None, b"source", "binary", root)
        compile_mock.assert_called_once_with(None, b"source", "binary")
        return result

    def test_generic_and_paths(self):
        graph, execution = self.graph()
        info, nodes, deps = self.capture(graph)
        self.assertEqual(info["compiler"], "binary")
        self.assertEqual(deps["edges"]["main"], [execution])
        self.assertEqual(deps["paths"][execution], ["main", execution])
        self.assertEqual(deps["instances"][execution]["type_arguments"], ["i64"])
        self.assertIsNone(deps["cycle"])
        self.assertIn(execution, nodes)

    def test_reachable_cycle_and_unrelated_recursion(self):
        graph, _ = self.graph()
        extra = copy.deepcopy(graph["nodes"][-1])
        extra.update(
            id="other",
            body={"kind": "call", "callee": "other", "args": [], "type_id": "i64"},
        )
        graph["nodes"].append(extra)
        self.assertIsNone(self.capture(graph)[2]["cycle"])
        extra["body"]["callee"] = "main"
        graph["nodes"][-2]["body"] = {
            "kind": "call",
            "callee": "other",
            "args": [],
            "type_id": "i64",
        }
        self.assertEqual(self.capture(graph)[2]["cycle"], ["main", "other", "main"])

    def test_root_must_be_ordinary(self):
        graph, execution = self.graph()
        with self.assertRaises(ValueError):
            self.capture(graph, execution)

    def test_compiler_drift(self):
        graph, _ = self.graph()
        with patch.object(
            review, "compile_snapshot", return_value=(review.encode(graph), "changed")
        ):
            with self.assertRaisesRegex(ValueError, "compiler drift"):
                refinement_calls.snapshot(None, b"source", "expected", "main")

    def test_variant_cannot_rewrite_contract_or_dependency(self):
        nodes = {"root": {"body": 1, "ensures_graph": ["a"]}, "helper": {"body": 1}}
        changed = copy.deepcopy(nodes)
        changed["root"]["body"] = 2
        refinement_calls.same_contract(nodes, changed, "root")
        for key, field in (("root", "ensures_graph"), ("helper", "body")):
            bad = copy.deepcopy(changed)
            bad[key][field] = 3
            with self.assertRaisesRegex(ValueError, "contract or dependency"):
                refinement_calls.same_contract(nodes, bad, "root")

    def test_unrecognized_or_duplicate_body_refused(self):
        node = {"name": "pick", "params": []}
        one = b"fn pick() -> i64\n{\n    1\n}\n"
        for text in (one + one, b"fn pick() -> i64 { 1 }", one[:-2]):
            with self.assertRaises(ValueError):
                refinement_calls.variant(text, node, [], "0")


class OutlineVariantTests(unittest.TestCase):
    def envelope(self, raw):
        start = raw.index(b"fn ")
        name_start = raw.index(b"pick", start)
        row = dict(
            id="app.pick",
            kind="function",
            name="pick",
            start=start,
            end=len(raw),
            name_start=name_start,
            name_end=name_start + 4,
            children=[],
        )
        return dict(
            schema="semaprax.editor-buffer.v1",
            operation="outline",
            source_sha256=review.digest(raw),
            projection=dict(schema="semaprax.outline.v1", declarations=[row]),
        )

    def test_compact_and_crlf_edits_reconstruct(self):
        for raw in (
            b'module app;@id("app.pick")fn pick(x:i64)->i64{x}',
            b"fn pick(x: i64) -> i64\r\n{\r\n    x\r\n}",
        ):
            with self.subTest(raw=raw):
                span = refinement_calls.outline_selection(
                    raw, self.envelope(raw), "app.pick", "pick"
                )
                data, edits = refinement_calls.variant(
                    raw, {"name": "pick", "params": [{"name": "x"}]}, ["1"], "2", span
                )
                reconstructed = raw
                for edit in reversed(edits):
                    i = edit["offset"]
                    reconstructed = (
                        reconstructed[:i] + edit["insert"].encode() + reconstructed[i:]
                    )
                self.assertEqual(data, reconstructed)
                self.assertIn(b"if x == 1", data)
                if b"\r\n" in raw:
                    self.assertNotIn(b"\n", data.replace(b"\r\n", b""))

    def test_outline_tampering_and_mixed_endings_refused(self):
        raw = b"fn pick(x:i64)->i64{x}"
        for change in (
            lambda d: d.update(source_sha256="bad"),
            lambda d: d["projection"]["declarations"][0].update(end=1),
            lambda d: d["projection"]["declarations"].append(
                d["projection"]["declarations"][0]
            ),
        ):
            doc = self.envelope(raw)
            change(doc)
            with self.assertRaises(ValueError):
                refinement_calls.outline_selection(raw, doc, "app.pick", "pick")
        with self.assertRaises(ValueError):
            refinement_calls.variant(
                b"fn pick()->i64\r\n{\n0\r\n}", {"name": "pick", "params": []}, [], "1"
            )
