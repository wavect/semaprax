"""Fresh interface contracts, policy weakening and deterministic local replay."""

import copy
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import linked_labels as labels
from test_linked_nested import SOURCE

cli = labels.linked
encode = labels.review.encode
decode = labels.review.decode
ADAPTER = os.environ.get("SPX_LINKED_HIR")
SCRATCH = os.environ.get("SEMAPRAX_AUDIT_SCRATCH")
PROJECT = SOURCE.parent / "interfaces-project"
GATE = dict(kind="argument", function="ifc.interfaces.gate", index=0)
RETURN = dict(kind="return")
DENY = dict(data=[], control=[])
SIMPLE = """module labels.check;
@id("check.pass") fn pass(left: i64, right: i64) -> i64 { left }
@id("check.main") fn main() -> i64 { 0 }
"""


def policy(subject, root="check.pass", sink=RETURN):
    spec = labels.describe(subject[0], root, sink)["template"]
    spec["labels"] = [["email"]] + [[] for _ in spec["labels"][1:]]
    spec["allow"] = [dict(data=[], control=[]) for _ in spec["allow"]]
    return spec


@unittest.skipUnless(
    ADAPTER and SCRATCH, "supply SPX_LINKED_HIR and SEMAPRAX_AUDIT_SCRATCH"
)
class Live(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=SCRATCH)
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        self.src = self.base / "input.spx"
        self.src.write_text(SIMPLE)
        self.spec = self.base / "policy.json"

    def checked(self, path=None):
        return cli.checked(
            Path(ADAPTER), path or self.src, self.base, structured=True, interfaces=True
        )

    def invoke(self, exit_code, *args, src=None):
        run = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                labels.__file__,
                "--adapter",
                ADAPTER,
                "--scratch",
                self.base,
                "--source",
                src or self.src,
                *args,
            ],
            capture_output=True,
            timeout=30,
        )
        self.assertEqual(run.returncode, exit_code, run.stderr)
        if exit_code == 2:
            self.assertFalse(run.stdout)
        else:
            self.assertFalse(run.stderr)
        return run.stdout

    def test_interface_names_and_scalar_width(self):
        p = policy(self.checked())
        for new in (
            "right: i64, left: i64",
            "left: i64, right: bool",
            "left: i64, other: i64",
        ):
            self.src.write_text(SIMPLE.replace("left: i64, right: i64", new))
            with (
                self.subTest(new=new),
                self.assertRaisesRegex(ValueError, "interface mismatch"),
            ):
                labels.analyze(self.checked(), encode(p))
        self.src.write_text(SIMPLE.replace("{ left }", "{ right }"))
        self.assertEqual(
            labels.analyze(self.checked(), encode(p))["evaluation"]["decision"],
            "no_violation",
        )

    def test_inventory_drift_unchanged_leaf_ids(self):
        doc, header = self.checked(SOURCE)
        p = policy((doc, header), "nested.select")
        for change in ("type", "case", "field"):
            alt = copy.deepcopy(doc)
            if change == "type":
                alt["declarations"]["nested.inner"]["fields"][0][2] = "i32"
            elif change == "field":
                alt["declarations"]["nested.inner"]["fields"][0][1] = "renamed"
            else:
                alt["declarations"]["nested.state"]["cases"].append(
                    ["extra", "Extra", []]
                )
                alt["types"]["nested.state"]["cases"]["extra"] = []
            with (
                self.subTest(change=change),
                self.assertRaisesRegex(ValueError, "interface mismatch"),
            ):
                labels.analyze((alt, header), encode(p))

    def test_explicit_classification_no_implicit_public(self):
        subject = self.checked()
        desc = decode(self.invoke(0, "--describe", "check.pass"))
        self.assertEqual(desc["interface"]["sources"], [dict(index=0), dict(index=1)])
        self.assertEqual(desc["template"]["labels"], [None, None])
        p = policy(subject)
        for bad in (
            desc["template"],
            p | dict(labels=[[]]),
            p | dict(allow=[{"data": []}]),
            p | dict(require_visit=0),
            p | dict(interface=None),
            p | dict(extra=1),
        ):
            with self.assertRaises(ValueError):
                labels.analyze(subject, encode(bad))
        with self.assertRaises(ValueError):
            labels.analyze(subject, b'{"labels":[],"labels":[]}')

    def test_multi_label_join_and_mode_split(self):
        self.src.write_text(
            SIMPLE.replace("{ left }", "{ if left > 0 { left } else { right } }")
        )
        subject = self.checked()
        p = policy(subject) | dict(
            labels=[["email", "private"], ["email"]],
            allow=[dict(data=["email"], control=["private"])],
        )
        result = labels.report(labels.analyze(subject, encode(p)))
        routes = result["after"]["evaluation"]["routes"]
        self.assertEqual(
            routes,
            [
                [0, 0, "control", "email", 1, False],
                [0, 0, "control", "private", 1, True],
                [0, 0, "data", "email", 1, True],
                [0, 0, "data", "private", 1, False],
                [0, 1, "data", "email", 1, True],
            ],
        )
        row = decode(labels.render(result, True))["rows"][0]
        self.assertEqual(
            row, [["forbidden"], [[1], 5, [routes[0][:-1], routes[3][:-1]]], None, None]
        )

    def test_project_import_only_change(self):
        dest = self.base / "project"
        shutil.copytree(PROJECT, dest)
        manifest = dest / "semaprax.toml"
        spec = policy(self.checked(manifest), "ifc.interfaces.first_public", GATE)
        self.spec.write_bytes(encode(spec))
        args = ["--policy", self.spec, "--compact"]
        previous = self.invoke(0, *args, src=manifest)
        prior = self.base / "prior.json"
        prior.write_bytes(previous)
        lib = dest / "src/lib.spx"
        lib.write_text(lib.read_text().replace("\n    left\n", "\n    right\n", 1))
        self.assertEqual(
            manifest.read_bytes(), (PROJECT / "semaprax.toml").read_bytes()
        )
        self.invoke(2, *args, "--verify", prior, src=manifest)
        delta = decode(
            self.invoke(1, *args, "--before", PROJECT / "semaprax.toml", src=manifest)
        )["rows"][0][-1]
        self.assertEqual(delta["changes"], [[0, 0, "data", "email", 0, 1, None, False]])

    def test_allowed_route_increase_and_reverse(self):
        body = SIMPLE.replace(
            '@id("check.pass")',
            '@id("check.gate") fn gate(x: i64) -> i64 { x }\n@id("check.pass")',
        )
        self.src.write_text(body.replace("{ left }", "{ gate(left) }"))
        spec = policy(
            self.checked(), sink=dict(kind="argument", function="check.gate", index=0)
        )
        spec["allow"][0]["data"] = ["email"]
        self.spec.write_bytes(encode(dict(schema=labels.BATCH, policies=[spec])))
        changed = self.base / "more.spx"
        changed.write_text(body.replace("{ left }", "{ let v = gate(left); gate(v) }"))
        args = ["--policy", self.spec, "--before", self.src, "--compact"]
        self.invoke(0, *args, src=changed)
        row = decode(self.invoke(1, *args, "--deny-increase", src=changed))["rows"][0]
        self.assertEqual(row[0], ["increased"])
        self.assertEqual(
            row[3],
            dict(
                changes=[[0, 0, "data", "email", 1, 2, True, True]],
                visits=[[0, 1, 2]],
                widened=[],
            ),
        )
        self.invoke(0, "--policy", self.spec, "--before", changed, "--deny-increase")
        self.invoke(2, "--policy", self.spec, "--deny-increase")

    def test_unused_allowance_and_dropped_requirement(self):
        subject = self.checked()
        p = policy(subject) | dict(labels=[[], ["email"]])
        old = self.base / "old.json"
        old.write_bytes(encode(p))
        new = p | dict(
            allow=[dict(data=["unused"], control=[])],
            labels=[[], []],
            require_visit=False,
        )
        self.spec.write_bytes(encode(new))
        args = ["--policy", self.spec, "--before", self.src, "--before-policy", old]
        result = decode(self.invoke(0, *args))
        self.assertEqual(len(result["delta"]["widened"]), 3)
        self.assertFalse(result["delta"]["changes"])
        self.assertEqual(
            decode(self.invoke(1, *args, "--deny-widening"))["reasons"], ["widened"]
        )
        self.invoke(2, "--policy", self.spec, "--deny-widening")

    def test_batch_compact_replay_and_caps(self):
        subject = self.checked()
        p = policy(subject)
        packet = dict(schema=labels.BATCH, policies=[p, p | dict(labels=[[], []])])
        self.spec.write_bytes(encode(packet))
        args = ["--policy", self.spec, "--compact"]
        data = self.invoke(1, *args)
        compact = decode(data)
        self.assertEqual([row[0] for row in compact["rows"]], [["forbidden"], []])
        prior = self.base / "prior.json"
        prior.write_bytes(data)
        self.assertEqual(
            self.invoke(1, *args, "--verify", prior, "--max-bytes", str(len(data))),
            data,
        )
        self.invoke(2, *args, "--max-bytes", str(len(data) - 1))
        self.invoke(2, "--policy", self.spec, "--verify", prior)
        self.spec.write_bytes(encode(packet) + b" ")
        self.invoke(2, *args, "--verify", prior)
        self.spec.write_bytes(encode(packet))
        self.src.write_text(SIMPLE + "\n")
        self.invoke(2, *args, "--verify", prior)
        with (
            patch.object(cli, "MAX_BATCH_WORK", 1),
            self.assertRaisesRegex(ValueError, "aggregate work"),
        ):
            labels.analyze_input(subject, encode(packet))
        with self.assertRaisesRegex(ValueError, "invalid label batch"):
            labels.analyze_input(subject, encode(packet | dict(policies=[p] * 65)))

    def test_differing_interfaces_do_not_pair(self):
        subject = self.checked(SOURCE)
        first = labels.analyze(subject, encode(policy(subject, "nested.forward")))
        other = labels.analyze(subject, encode(policy(subject, "nested.reset")))
        with self.assertRaisesRegex(ValueError, "incompatible interfaces"):
            labels.compare(first, other)
        with self.assertRaisesRegex(ValueError, "cardinality"):
            labels.compare(dict(items=[first]), dict(items=[first, first]))
        with self.assertRaisesRegex(ValueError, "incompatible policy forms"):
            labels.compare(dict(items=[first]), first)

    def test_omitted_visits_are_explicit(self):
        subject = self.checked(SOURCE)
        p = policy(subject, "nested.empty")
        with self.assertRaisesRegex(ValueError, "not visited"):
            labels.analyze(subject, encode(p))
        after = labels.analyze(subject, encode(p | dict(require_visit=False)))
        self.assertEqual(after["evaluation"]["visits"], [1, 0, 0, 0, 0])
        self.assertEqual(after["evaluation"]["routes"], [])
