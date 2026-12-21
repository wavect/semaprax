"""Cross-check nested selectors, variant presence, and complete matrices."""

import copy
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import linked_matrix as matrix
import linked_review as cli

ADAPTER = os.environ.get("SPX_LINKED_HIR")
SCRATCH = os.environ.get("SEMAPRAX_AUDIT_SCRATCH")
SOURCE = (
    Path(__file__).resolve().parents[2]
    / "benchmarks/cross-language-v1/ailang/ifc/nested.spx"
)
STATE = {"field": "nested.envelope.state"}
ITEM = {"case": "nested.state.full", "field": "nested.state.full.item"}
TAG = {"tag": True}
INNER = {"field": "nested.outer.inner"}
OTHER = {"field": "nested.outer.other"}
PRIVATE = {"field": "nested.inner.private"}
PUBLIC = {"field": "nested.inner.public"}


def path(*parts):
    return {"path": list(parts)}


def question(root, *sources, sink=None):
    return dict(
        schema="semaprax.linked-policy.v2",
        root="nested." + root,
        sources=[{"index": 0, **s} for s in sources],
        sink={"kind": "return", **(sink or {})},
    )


def policy(root, **extra):
    return (
        dict(
            schema="semaprax.linked-matrix-policy.v1",
            root="nested." + root,
            sink={"kind": "return"},
        )
        | extra
    )


class Limits(unittest.TestCase):
    def test_match_join_model(self):
        # Unit model for joins of aggregate alternatives. The source verifier
        # reserves direct aggregate-valued match arms (SPX-T258).
        structures = cli.structures
        analysis = structures.Analysis(
            dict(
                schema=structures.Analysis.schema,
                functions=[{"id": "model.root"}],
                types={},
                project=None,
            )
        )
        clean = structures.Value({})
        selector = structures.Value({(0, "control"): ()})
        payload = structures.Value({(1, "data"): ()})
        full = structures.Aggregate(
            "choice", {"slot": payload}, frozenset(["full"]), clean
        )
        empty = structures.Aggregate("choice", {}, frozenset(["empty"]), clean)
        same = analysis.alternatives([(selector, full), (selector, full)])
        self.assertEqual(same.tag.paths, {})
        different = analysis.alternatives([(selector, full), (selector, empty)])
        self.assertEqual(different.tag.paths, selector.paths)
        self.assertEqual(different.fields["slot"].paths, selector.paths | payload.paths)
        with self.assertRaisesRegex(ValueError, "incompatible"):
            analysis.alternatives([(selector, empty), (selector, payload)])

    def test_inventory(self):
        for mapping in ({"f": "unknown"}, {"wrong": "r"}, {"f": "r"}, []):
            with self.subTest(mapping=mapping), self.assertRaises(ValueError):
                cli.structures.inventory(
                    {"r": dict(kind="record", fields=["f"], field_types=mapping)}
                )
        types = {}
        for i in range(9):
            name = f"f{i}"
            types[str(i)] = dict(
                kind="record",
                fields=[name],
                field_types={name: str(i - 1)} if i else {},
            )
        with self.assertRaisesRegex(ValueError, "overdeep"):
            cli.structures.inventory(types)
        del types["8"]
        cli.structures.inventory(types)

    def test_empty_shapes_refuse_instead_of_expanding(self):
        doc = dict(
            types={"t": dict(kind="record", fields=[])},
            functions=[dict(id="nested.x", param_types=["t"], result="scalar")],
        )
        with self.assertRaisesRegex(ValueError, "empty record"):
            matrix.derive(doc, policy("x"))


@unittest.skipUnless(
    ADAPTER and SCRATCH, "supply SPX_LINKED_HIR and SEMAPRAX_AUDIT_SCRATCH"
)
class Live(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.subject = cli.checked(Path(ADAPTER), SOURCE, Path(SCRATCH), structured=True)

    def report(self, *args, **kwargs):
        return cli.evaluate(self.subject, cli.review.encode(question(*args, **kwargs)))

    def test_transitive_ineligible_and_depth_limit(self):
        with tempfile.TemporaryDirectory(dir=SCRATCH) as tmp:
            src = Path(tmp) / "depth.spx"
            for leaf in ("i64", "string"):
                levels = []
                for i in range(9):
                    typ = f"R{i - 1}" if i else leaf
                    levels.append(
                        f'@id("depth.r{i}") record R{i} {{ @id("depth.r{i}.field") field: {typ}, }}'
                    )
                src.write_text(
                    "module depth.probe;\n"
                    + "\n".join(reversed(levels))
                    + '\n@id("depth.main") fn main() -> i64 { 0 }\n'
                )
                doc, _ = cli.checked(Path(ADAPTER), src, Path(SCRATCH), structured=True)
                expected = {f"depth.r{i}" for i in range(8)} if leaf == "i64" else set()
                self.assertEqual(set(doc["types"]), expected)

    def test_direct_match_diagnostic(self):
        with tempfile.TemporaryDirectory(dir=SCRATCH) as tmp:
            src = Path(tmp) / "direct.spx"
            src.write_text(
                SOURCE.read_text()
                + '\n@id("nested.direct") fn direct(s: Signal, data: Outer) -> Outer { match s { Signal::On { code } => data, Signal::Off {} => reset(data), } }\n'
            )
            res = subprocess.run(
                [ADAPTER, "--structured", src], capture_output=True, timeout=30
            )
            self.assertNotEqual(res.returncode, 0)
            self.assertIn(b"SPX-T258", res.stderr)
            self.assertFalse(res.stdout)

    def test_forward_reference_and_updates(self):
        self.assertEqual(
            self.subject[0]["types"]["nested.envelope"]["field_types"],
            {"nested.envelope.state": "nested.state"},
        )
        sources = [
            path(parent, field)
            for parent in (INNER, OTHER)
            for field in (PRIVATE, PUBLIC)
        ]
        for root, select, expected in [
            ("forward", path(OTHER, PRIVATE), [[2, "data", 1]]),
            ("copy", path(INNER, PUBLIC), [[0, "data", 1]]),
            ("reset", path(INNER, PRIVATE), []),
            ("reset", path(OTHER, PRIVATE), [[2, "data", 1]]),
            ("wrap", path(STATE, ITEM, OTHER, PUBLIC), [[3, "data", 1]]),
        ]:
            with self.subTest(root=root, select=select):
                self.assertEqual(
                    cli.counts(self.report(root, *sources, sink=select)), expected
                )

    def test_nested_tags_and_payloads(self):
        sources = [
            path(STATE, TAG),
            path(STATE, ITEM, INNER, PUBLIC),
            path(STATE, ITEM, OTHER, PUBLIC),
        ]
        self.assertEqual(
            cli.counts(self.report("select", *sources)),
            [[0, "control", 1], [1, "data", 1]],
        )
        # A root is not its own argument call boundary.
        sink = dict(
            kind="argument",
            function="nested.choose",
            index=0,
            **path(ITEM, INNER, PRIVATE),
        )
        sources = [TAG, path(ITEM, INNER, PRIVATE)]
        self.assertEqual(
            cli.counts(self.report("choose", *sources, sink=TAG)),
            [[0, "control", 1], [1, "control", 1]],
        )
        self.assertEqual(cli.counts(self.report("same", *sources, sink=TAG)), [])
        self.assertEqual(
            cli.counts(
                self.report(
                    "same",
                    *sources,
                    {"index": 1, **path(INNER, PRIVATE)},
                    sink=path(ITEM, INNER, PRIVATE),
                )
            ),
            [[0, "control", 1], [2, "data", 1]],
        )
        self.assertEqual(self.report("choose", *sources, sink=sink)["boundaries"], 0)
        self.assertEqual(
            self.report("empty", {}, sink=path(STATE, ITEM, OTHER, PRIVATE))[
                "boundaries"
            ],
            0,
        )
        with self.assertRaisesRegex(ValueError, "not visited"):
            matrix.matrix(
                self.subject, cli.review.encode(policy("empty", require_visit=True))
            )

    def test_guarded_nested_result(self):
        sources = [
            path(STATE, TAG),
            path(STATE, ITEM, INNER, PRIVATE),
            path(STATE, ITEM, OTHER, PRIVATE),
            {"index": 1, **path(INNER, PRIVATE)},
        ]
        self.assertEqual(
            cli.counts(self.report("replace", *sources, sink=path(INNER, PRIVATE))),
            [[0, "control", 1], [1, "control", 1], [3, "control", 1], [3, "data", 1]],
        )

    def test_wrong_owner_and_duplicate_refuse(self):
        for item in (
            path(),
            path(STATE),
            path(STATE, ITEM),
            path(STATE, TAG, PRIVATE),
            path(STATE, ITEM, PRIVATE),
            path(STATE, ITEM, INNER, PRIVATE, OTHER),
            path(STATE, ITEM, INNER, {"tag": True}),
            path(STATE, []),
        ):
            with self.subTest(item=item), self.assertRaises(ValueError):
                self.report("select", item)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.report("select", path(STATE, TAG), path(STATE, TAG))
        doc, header = copy.deepcopy(self.subject)
        del doc["types"]["nested.outer"]["field_types"]["nested.outer.inner"]
        with self.assertRaises(ValueError):
            cli.evaluate(
                (doc, header),
                cli.review.encode(
                    question("probe_declared_private", path(INNER, PRIVATE))
                ),
            )

    def test_matrix_order_argument_and_counts(self):
        raw = cli.review.encode(
            policy(
                "probe_position_matched",
                sink={"kind": "argument", "function": "nested.take", "index": 0},
                require_visit=True,
            )
        )
        receipt = matrix.matrix(self.subject, raw)
        compact = cli.review.decode(matrix.render(receipt, True))
        self.assertEqual(len(compact["sources"]), 4)
        self.assertEqual(
            [row[1:] for row in compact["questions"]],
            [[1, [[i, "data", 1]]] for i in range(4)],
        )
        self.assertEqual(
            [row[0]["path"] for row in compact["questions"]],
            [s["path"] for s in compact["sources"]],
        )
        raw = cli.review.encode(policy("replace"))
        compact = cli.review.decode(
            matrix.render(matrix.matrix(self.subject, raw), True)
        )
        self.assertEqual(
            compact["questions"][0][2],
            [[0, "control", 1], [1, "control", 1], [5, "control", 1], [5, "data", 1]],
        )

    def test_matrix_live_replay_drift_and_limits(self):
        with tempfile.TemporaryDirectory(dir=SCRATCH) as tmp:
            src = Path(tmp) / "source.spx"
            src.write_bytes(SOURCE.read_bytes())
            spec = Path(tmp) / "policy.json"
            spec.write_bytes(cli.review.encode(policy("copy")))
            prior = Path(tmp) / "prior.json"

            def invoke(code, *extra):
                p = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        matrix.__file__,
                        "--adapter",
                        ADAPTER,
                        "--source",
                        src,
                        "--policy",
                        spec,
                        "--scratch",
                        tmp,
                        "--compact",
                        *extra,
                    ],
                    capture_output=True,
                    timeout=30,
                )
                self.assertEqual(p.returncode, code, p.stderr)
                if code == 2:
                    self.assertFalse(p.stdout)
                return p.stdout

            data = invoke(1)
            prior.write_bytes(data)
            self.assertEqual(invoke(1, "--verify", prior), data)
            invoke(2, "--max-bytes", str(len(data) - 1))
            prior.write_bytes(data[:-1])
            invoke(2, "--verify", prior)
            prior.write_bytes(data)
            src.write_bytes(src.read_bytes() + b"\n")
            invoke(2, "--verify", prior)
            src.write_bytes(SOURCE.read_bytes())
            spec.write_bytes(spec.read_bytes() + b" ")
            invoke(2, "--verify", prior)
            spec.write_bytes(cli.review.encode(policy("empty", require_visit=True)))
            invoke(2)
            spec.write_bytes(cli.review.encode(policy("empty")))
            self.assertEqual(cli.review.decode(invoke(0))["decision"], "no_violation")
