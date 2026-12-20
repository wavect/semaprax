import importlib.util
import json
import os
import subprocess
import tempfile
import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parametric


def expression(kind, typ, **kw):
    return dict(kind=kind, type_id=typ, ownership_mode="value", **kw)


def place(name, typ):
    return expression("place", typ, place=dict(root=name, projections=[]))


def template():
    typ = "parameter:1:f:0"
    ref = dict(kind="type_parameter", owner="f", index=0)
    x, y, result = (place(name, typ) for name in ("x", "y", "r"))
    eq = expression("binary", "bool", op="==", left=result, right=x)
    node = dict(
        id="f",
        kind="function_template",
        effects=[],
        type_parameters=[dict(id=typ, owner="f", index=0)],
        params=[dict(id=name, type=ref, ownership_mode="value") for name in ("x", "y")],
        return_type=ref,
        result_id="r",
        requires_graph=[],
        ensures_graph=[eq],
        body=x,
    )
    return node, y


class ParametricTests(unittest.TestCase):
    def test_identity_and_canonical_countermodel(self):
        node, y = template()
        self.assertEqual(parametric.prove(node)["status"], "proved")
        node["body"] = y
        result = parametric.prove(node)
        self.assertEqual(result["status"], "refuted")
        self.assertEqual(
            [x["value"] for x in result["obligations"][0]["countermodel"]], [0, 1]
        )

    def test_owner_and_unsupported_rejected(self):
        node, _ = template()
        node["type_parameters"][0]["owner"] = "other"
        self.assertEqual(parametric.prove(node)["status"], "incomplete")
        node, _ = template()
        node["body"] = expression("call", "parameter:1:f:0")
        self.assertEqual(parametric.prove(node)["status"], "incomplete")

    def test_empty_admission_and_conditional(self):
        node, y = template()
        node["requires_graph"] = [expression("bool", "bool", value=False)]
        self.assertEqual(parametric.prove(node)["domain"], "empty")
        node["requires_graph"] = []
        node["body"] = expression(
            "if",
            "parameter:1:f:0",
            condition=expression("bool", "bool", value=True),
            **{"then": copy.deepcopy(node["body"]), "else": y},
        )
        self.assertEqual(parametric.prove(node)["status"], "proved")

    def test_partition_coverage_and_limits(self):
        for size, count in enumerate([1, 1, 2, 5, 15]):
            self.assertEqual(len(set(parametric.partitions(size))), count)
        node, _ = template()
        node["ensures_graph"] = []
        self.assertEqual(parametric.prove(node)["status"], "incomplete")
        node, _ = template()
        node["params"] *= 3
        self.assertEqual(parametric.prove(node)["status"], "incomplete")

    def test_unreachable_arm_and_precondition(self):
        node, y = template()
        node["requires_graph"] = [
            expression("binary", "bool", op="==", left=node["body"], right=y)
        ]
        node["body"] = y
        self.assertEqual(parametric.prove(node)["status"], "proved")
        node["body"] = expression(
            "if",
            y["type_id"],
            condition=expression("bool", "bool", value=True),
            **{"then": y, "else": expression("call", y["type_id"])},
        )
        self.assertEqual(parametric.prove(node)["status"], "incomplete")


# These end-to-end cases require the caller's compiler and optional Z3 wheel.


@unittest.skipUnless(
    os.environ.get("SPX")
    and Path(os.environ["SPX"]).is_absolute()
    and importlib.util.find_spec("z3") is not None,
    "set absolute SPX and install z3-solver for live template proofs",
)
class LiveParametricTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(__file__).resolve().parents[2]
        temp = tempfile.TemporaryDirectory(
            prefix="template-test-", dir=self.root / "target"
        )
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.source = self.work / "probe.spx"

    def cli(self, driver, expected, *extra):
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                self.root / "scripts/graph_review" / driver,
                "--compiler",
                os.environ["SPX"],
                "--source",
                self.source,
                "--scratch",
                self.work,
                *extra,
            ],
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(result.returncode, expected, result.stderr)
        if expected == 2:
            self.assertEqual(result.stdout, b"")
            self.assertIn(b"refused", result.stderr)
        else:
            self.assertEqual(result.stderr, b"")
        return result.stdout

    def fixture(self, case):
        return (
            self.root
            / "benchmarks/cross-language-v1/vera/calls"
            / ("generic_" + case + ".spx")
        ).read_bytes()

    def check_model(self, row, bad):
        self.assertEqual(row["id"], "lib.keep")
        self.assertEqual(row["status"], "refuted" if bad else "proved")
        self.assertEqual(row["domain"], "nonempty")
        self.assertEqual(row["partitions"], 2)
        obligation = row["obligations"][0]
        self.assertEqual(
            (obligation["phase"], obligation["index"], obligation["status"]),
            ("ensures", 0, "refuted" if bad else "proved"),
        )
        self.assertEqual(
            obligation["countermodel"],
            [
                dict(type="parameter:8:lib.keep:0", value=0),
                dict(type="parameter:8:lib.keep:0", value=1),
            ]
            if bad
            else None,
        )

    def test_unused_v14_good_and_bad(self):
        for bad in (False, True):
            with self.subTest(bad=bad):
                original = self.fixture("bad" if bad else "good")
                data = original.split(b'@id("app.main")')[0] + (
                    b'@id("app.main") fn main() -> i64 ensures result == 0 { 0 }\n'
                )
                self.source.write_bytes(data)
                doc = json.loads(self.cli("prove_templates.py", 3 if bad else 0))
                self.assertEqual(doc["input"]["schema"], "semaprax.graph.v14")
                self.assertEqual(len(doc["templates"]), 1)
                self.check_model(doc["templates"][0], bad)
                self.assertEqual(doc["templates"][0]["instances"], [])

    def test_v34_against_concrete_proofs_and_receipts(self):
        for bad in (False, True):
            with self.subTest(bad=bad):
                data = self.fixture("bad" if bad else "good")
                self.source.write_bytes(data)
                code = 3 if bad else 0
                raw = self.cli("prove_templates.py", code)
                doc = json.loads(raw)
                self.assertEqual(doc["input"]["schema"], "semaprax.graph.v34")
                self.assertEqual(len(doc["templates"]), 1)
                row = doc["templates"][0]
                self.check_model(row, bad)
                concrete = json.loads(self.cli("prove_calls.py", code))
                instances = [
                    r for r in concrete["functions"] if r.get("template") == "lib.keep"
                ]
                self.assertEqual(
                    {tuple(r["type_arguments"]) for r in instances},
                    {("bool",), ("i64",)},
                )
                self.assertEqual(row["instances"], sorted(r["id"] for r in instances))
                for instance in instances:
                    self.assertEqual(instance["status"], "refuted" if bad else "proved")
                    if bad:
                        failures = [
                            o
                            for o in instance["obligations"]
                            if o["status"] == "refuted"
                        ]
                        self.assertEqual(len(failures), 1)
                        self.assertEqual(
                            failures[0]["replay"]["mode"], "interpreter_wrapper"
                        )
                        self.assertEqual(
                            failures[0]["replay"]["failure"]["function"], instance["id"]
                        )
                        self.assertEqual(
                            failures[0]["replay"]["failure"]["phase"], "ensures"
                        )
                if bad:
                    main = next(
                        r for r in concrete["functions"] if r["id"] == "app.main"
                    )
                    failures = [
                        o for o in main["obligations"] if o["status"] == "refuted"
                    ]
                    self.assertEqual(failures[0]["replay"]["mode"], "interpreter_trace")
                receipt = self.work / "receipt.json"
                receipt.write_bytes(raw)
                compact = self.cli(
                    "prove_templates.py", code, "--verify", receipt, "--compact"
                )
                short = json.loads(compact)
                self.assertEqual(short["schema"], "semaprax.compact-template-proof.v1")
                self.assertEqual(short["templates"], doc["templates"])
                import hashlib

                self.assertEqual(
                    short["full"], "sha256:" + hashlib.sha256(raw).hexdigest()
                )
                self.cli(
                    "prove_templates.py",
                    2,
                    "--compact",
                    "--max-bytes",
                    str(len(compact) - 1),
                )
                self.source.write_bytes(data + b"\n")
                self.cli("prove_templates.py", 2, "--verify", receipt)
                self.source.write_bytes(data)
                receipt.write_bytes(compact)
                self.cli("prove_templates.py", 2, "--verify", receipt)

    def test_unused_conditional_with_local(self):
        data = b"""module probe;

@id("lib.choose")
fn choose<T>(x: T, y: T, take: bool) -> T
    ensures result == if take { x } else { y }
{
    let chosen = if take { x } else { y };
    chosen
}

@id("app.main")
fn main() -> i64 ensures result == 0 { 0 }
"""
        self.source.write_bytes(data)
        row = json.loads(self.cli("prove_templates.py", 0))["templates"][0]
        self.assertEqual(row["partitions"], 4)
        self.assertEqual(row["status"], "proved")
        self.source.write_bytes(data.replace(b"    chosen\n", b"    y\n"))
        row = json.loads(self.cli("prove_templates.py", 3))["templates"][0]
        model = row["obligations"][0]["countermodel"]
        self.assertEqual([x["value"] for x in model], [0, 1, True])
