"""Checked Copy variant arms, record projections and independent backend witnesses."""

from itertools import product
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import linked_wide as wide

FIXTURE = (
    Path(__file__).resolve().parents[2]
    / "benchmarks/cross-language-v1/ailang/ifc/direct.spx"
)
INPUT = FIXTURE.with_suffix(".spx.in")
ENV = ("SPX", "SPX_TRANSPOSE", "SPX_LINKED_HIR", "SEMAPRAX_AUDIT_SCRATCH")
MIN = -(1 << 63)


def run(*cmd, data=None, code=0):
    p = subprocess.run(cmd, input=data, capture_output=True, timeout=60)
    if p.returncode != code:
        raise AssertionError((cmd, p.returncode, p.stdout[:1200], p.stderr[:1200]))
    return p


def literal(x):
    return "-9223372036854775807 - 1" if x == MIN else str(x).lower()


def corpus():
    calls = []
    for x, present, enabled in product(
        [MIN, MIN + 1, -7, -1, 0, 1, 7, (1 << 63) - 1], (False, True), (False, True)
    ):
        active = present and enabled
        expected = x if active else 7
        # Both a true and two deliberately false assertions for each input.
        for value, flag, wanted in [
            (expected, active, True),
            (int(expected == 0), active, False),
            (expected, not active, False),
        ]:
            args = ", ".join(map(literal, (x, present, enabled, value, flag)))
            calls.append(
                f"    if probe({args}) != {literal(wanted)} {{ failures = failures + 1; }}\n"
            )
    return (
        '@id("direct.corpus")\nfn corpus() -> i64\n{\n    let mut failures = 0;\n'
        + "".join(calls)
        + "    failures\n}\n\n"
    )


@unittest.skipUnless(
    all(os.getenv(k) for k in ENV), "requires CLI and both Rust helpers"
)
class Direct(unittest.TestCase):
    def setUp(self):
        self.spx, self.tool, self.adapter, base = (Path(os.environ[k]) for k in ENV)
        tmp = tempfile.TemporaryDirectory(dir=base)
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.raw = INPUT.read_bytes()
        self.converted = run(self.tool, "direct.record", data=self.raw).stdout
        self.assertEqual(self.converted, FIXTURE.read_bytes())
        self.path = self.tmp / "direct.spx"
        self.path.write_bytes(self.converted)

    def tearDown(self):
        self.assertEqual(INPUT.read_bytes(), self.raw)
        self.assertEqual(self.path.read_bytes(), self.converted)

    def test_graph(self):
        original = self.tmp / "original.spx"
        original.write_bytes(self.raw)
        errors = run(self.spx, "check", original, "--json", code=1).stdout.splitlines()
        self.assertEqual([json.loads(r)["code"] for r in errors], ["SPX-T258"] * 2)
        self.assertEqual(original.read_bytes(), self.raw)
        run(self.spx, "fmt", self.path, "--check")
        graph = json.loads(run(self.spx, "graph", self.path).stdout)
        nodes = {r["id"]: r for r in graph["nodes"]}
        for name, last in [("different", "no"), ("same", "yes")]:
            expr = nodes["direct." + name]["body"]["tail"]
            self.assertEqual(expr["kind"], "match")
            self.assertEqual(
                [a["value"]["case"] for a in expr["arms"]],
                ["direct.output.yes", "direct.output." + last],
            )
        record = nodes["direct.record"]["body"]["tail"]
        self.assertEqual(record["kind"], "construct_record")
        self.assertEqual(
            [(f["field"], f["value"]["kind"]) for f in record["fields"]],
            [("direct.pair.value", "match"), ("direct.pair.ok", "match")],
        )

    def test_policy(self):
        checked = wide.linked.checked(
            self.adapter, self.path, self.tmp, structured=True, interfaces=True
        )
        for name, flag, payload in (
            ("different", 0, 1),
            ("same", None, 1),
            ("record", 0, 1),
        ):
            description = wide.describe(
                checked[0], "direct." + name, dict(kind="return")
            )
            axes = description["interface"]
            self.assertEqual(
                axes["sources"],
                [
                    dict(index=0, tag=True),
                    dict(
                        index=0, case="direct.input.item", field="direct.input.item.v"
                    ),
                    dict(index=1),
                ],
            )
            self.assertEqual(
                axes["sinks"],
                [
                    dict(kind="return", field="direct.pair.ok"),
                    dict(kind="return", field="direct.pair.value"),
                ]
                if name == "record"
                else [
                    dict(kind="return", tag=True),
                    dict(
                        kind="return",
                        case="direct.output.yes",
                        field="direct.output.yes.value",
                    ),
                ],
            )
            policy = description["template"]
            policy["labels"] = [["tag"], ["v"], ["enabled"]]
            policy["allow"] = [dict(data=[], control=[]) for _ in range(2)]
            expected = []
            for sink in range(2):
                if sink in (flag, payload):
                    expected.append([sink, 0, "control", "tag", 1, False])
                    if sink == payload:
                        expected.append([sink, 1, "data", "v", 1, False])
                    expected.append([sink, 2, "control", "enabled", 1, False])
            result = wide.analyze(checked, wide.review.encode(policy))["evaluation"]
            self.assertEqual(
                result, dict(decision="deny", visits=[1, 1], routes=expected)
            )
            for sink, _, mode, label, *_ in expected:
                policy["allow"][sink][mode].append(label)
                policy["allow"][sink][mode].sort()
            self.assertEqual(
                wide.analyze(checked, wide.review.encode(policy))["evaluation"][
                    "decision"
                ],
                "no_violation",
            )

    def test_refusals(self):
        before, target = self.raw.split(b'@id("direct.record")')
        for old, new in [
            (b"if enabled", b"if v + 1 > 0"),
            (b"value: v", b"value: v + 1"),
            (b"value: v, ok: true", b"ok: true, value: v"),
            (b"value: v", b"value: missing"),
            (b"match input", b"match (if enabled { input } else { input })"),
            (b"    0\n", b"    missing\n"),
        ]:
            changed = before + b'@id("direct.record")' + target.replace(old, new, 1)
            self.assertNotEqual(changed, self.raw)
            self.refuse(changed)
        self.refuse(self.converted)
        self.refuse(b"// keep\n" + self.raw)
        self.refuse(b"x" * 65537)
        self.refuse(b"\xff")
        self.refuse(self.raw, "direct.different")
        self.refuse(self.raw, "missing")
        comparison = (
            before
            + b'@id("direct.record")'
            + target.replace(b"if enabled", b"if v > 0", 1)
        )
        self.assertEqual(
            run(self.tool, "direct.record", data=comparison).stdout.count(b"if v > 0"),
            2,
        )

    def refuse(self, source, root="direct.record"):
        p = run(self.tool, root, data=source, code=2)
        self.assertEqual(p.stdout, b"")
        self.assertEqual(p.stderr, b"record-match: unsupported input\n")

    def test_backends(self):
        source = self.tmp / "corpus.spx"
        prefix = self.converted.decode().split('@id("direct.main")')[0]
        source.write_text(
            prefix
            + corpus()
            + '@id("direct.main")\nfn main() -> i64\n{\n    corpus()\n}\n'
        )
        self.assertEqual(run(self.spx, "run", source).stdout, b"0\n")
        binary = self.tmp / "native"
        run(self.spx, "build", source, "--target", "native", "-o", binary)
        self.assertEqual(run(binary).stdout, b"0\n")
        web = self.tmp / "web"
        run(self.spx, "build", source, "--target", "web", "-o", web)
        runner = Path(__file__).resolve().parents[1] / "verify-web.mjs"
        self.assertEqual(run("node", runner, web, "0").stdout, b"0\n")
