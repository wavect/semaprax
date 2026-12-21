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

MORE = """
@id("direct.nested")
fn nested(input: Input, enabled: bool, fallback: i64) -> Pair
{
    match input {
        Input::Item { v } if enabled => Pair { value: v, ok: true },
        _ => match input {
            Input::Item { v } if v > 0 => Pair { value: fallback, ok: true },
            _ => Pair { value: 7, ok: false },
        },
    }
}

@id("direct.unreachable")
fn unreachable(secret: i64) -> Pair
{
    let known = Input::Empty {};
    match known {
        Input::Item { v } => Pair { value: secret, ok: true },
        Input::Empty {} => Pair { value: 9, ok: false },
    }
}

@id("direct.extra")
fn extra(x: i64, present: bool, enabled: bool, expected: i64, active: bool) -> bool
{
    let input = if present { Input::Item { v: x } } else { Input::Empty {} };
    let pair = nested(input, enabled, 42);
    let fixed = unreachable(x);
    pair.value == expected && pair.ok == active && fixed.value == 9 && !fixed.ok
}

"""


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
        positive = present and x > 0
        args = ", ".join(
            map(
                literal,
                (
                    x,
                    present,
                    enabled,
                    x if active else 42 if positive else 7,
                    active or positive,
                ),
            )
        )
        calls.append(f"    if !extra({args}) {{ failures = failures + 1; }}\n")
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
        self.original = self.tmp / "original.spx"
        self.original.write_bytes(self.raw)

    def tearDown(self):
        self.assertEqual(INPUT.read_bytes(), self.raw)
        self.assertEqual(self.path.read_bytes(), self.converted)
        self.assertEqual(self.original.read_bytes(), self.raw)

    def test_graph(self):
        # A scalar scrutinee is still outside this profile.
        bad = self.tmp / "scalar.spx"
        bad.write_bytes(
            self.raw.replace(
                b"match input { Input::Item { v } if enabled => Pair { value: v",
                b"match enabled { true => Pair { value: 1",
            )
        )
        errors = run(self.spx, "check", bad, "--json", code=1).stdout.splitlines()
        self.assertEqual([json.loads(r)["code"] for r in errors], ["SPX-T258"] * 2)
        run(self.spx, "fmt", self.original, "--check")
        original = json.loads(run(self.spx, "graph", self.original).stdout)
        direct = next(n for n in original["nodes"] if n["id"] == "direct.record")[
            "body"
        ]["tail"]
        self.assertEqual(direct["kind"], "match")
        self.assertEqual(
            [arm["value"]["record"] for arm in direct["arms"]], ["direct.pair"] * 2
        )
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
        for path in (self.original, self.path):
            with self.subTest(path=path):
                self.check_policy(path)

    def check_policy(self, path):
        checked = wide.linked.checked(
            self.adapter, path, self.tmp, structured=True, interfaces=True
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

    def test_guard_fallthrough_and_unreachable(self):
        path = self.tmp / "extra.spx"
        path.write_text(self.raw.decode() + MORE)
        checked = wide.linked.checked(
            self.adapter, path, self.tmp, structured=True, interfaces=True
        )
        for name, labels in [
            ("unreachable", ["secret"]),
            ("nested", ["tag", "v", "enabled", "fallback"]),
        ]:
            policy = wide.describe(checked[0], "direct." + name, dict(kind="return"))[
                "template"
            ]
            policy["labels"] = [[s] for s in labels]
            policy["allow"] = [dict(data=[], control=[]) for _ in range(2)]
            result = wide.analyze(checked, wide.review.encode(policy))["evaluation"]
            self.assertEqual(result["visits"], [1, 1])
            expected = []
            if name == "nested":
                expected = [
                    (sink, i, "control", labels[i])
                    for sink in (0, 1)
                    for i in (0, 1, 2)
                ]
                expected += [(1, 1, "data", "v"), (1, 3, "data", "fallback")]
            self.assertCountEqual([tuple(r[:4]) for r in result["routes"]], expected)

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
        for name, data in [("original", self.raw), ("converted", self.converted)]:
            with self.subTest(form=name):
                self.check_backends(name, data)

    def check_backends(self, name, data):
        source = self.tmp / (name + "-corpus.spx")
        prefix = data.decode().split('@id("direct.main")')[0]
        source.write_text(
            prefix
            + MORE
            + corpus()
            + '@id("direct.main")\nfn main() -> i64\n{\n    corpus()\n}\n'
        )
        self.check_execution(source, name)

    def test_ownership_boundary_and_lazy_selection(self):
        declarations = """module selected;
@id("sel.r") record R { @id("sel.r.value") value: i64, }
"""
        source = self.tmp / "selected.spx"
        source.write_text(
            declarations
            + """
@id("sel.main") fn main() -> i64 {
    let input = Option<string>::None {};
    let pair = match own input {
        Option::Some { value: text } => R { value: string_len(text) },
        Option::None {} => R { value: 0 },
    };
    pair.value
}
"""
        )
        bad = run(self.spx, "check", source, "--json", code=1).stdout.splitlines()
        self.assertEqual([json.loads(r)["code"] for r in bad].count("SPX-T258"), 2, bad)
        source.write_text(
            declarations
            + """
@id("sel.pick") fn pick(input: Option<i64>, divisor: i64) -> R {
    match input {
        Option::Some { value } if value > 0 => R { value: value },
        Option::Some { value } => R { value: 10 / divisor },
        Option::None {} => R { value: 1 },
    }
}
@id("sel.main") fn main() -> i64 {
    let taken = pick(Option<i64>::Some { value: 5 }, 0);
    let second = pick(Option<i64>::Some { value: 0 }, 2);
    let missing = pick(Option<i64>::None {}, 0);
    if taken.value == 5 && second.value == 5 && missing.value == 1 { 0 } else { 1 }
}
"""
        )
        self.check_execution(source, "lazy")

    def test_field_limit_and_scalar_carriers(self):
        types = ["i64", "i32", "u8", "usize", "bool", "char", "f32", "f64"]
        literals = ["-19", "29i32", "255u8", "3usize", "true", "'z'", "1.5f32", "2.5"]

        def wide_source(count):
            fields = "\n".join(
                f'@id("wide.r.f{i}") f{i}: {types[i % 8]},' for i in range(count)
            )
            values = ", ".join(f"f{i}: {literals[i % 8]}" for i in range(count))
            compare = " && ".join(f"r.f{i} == {literals[i % 8]}" for i in range(count))
            return f"""module wide;
@id("wide.r") record R {{ {fields} }}
@id("wide.s") variant S {{ @id("wide.s.on") On, @id("wide.s.off") Off, }}
@id("wide.select") fn select(s:S) -> R {{
    match s {{ S::On {{}} => R {{ {values} }}, S::Off {{}} => R {{ {values} }}, }}
}}
@id("wide.main") fn main() -> i64 {{
    let r = select(S::Off {{}});
    if {compare} {{ 0 }} else {{ 1 }}
}}
"""

        source = self.tmp / "wide.spx"
        source.write_text(wide_source(9))
        bad = run(self.spx, "check", source, "--json", code=1).stdout.splitlines()
        self.assertEqual([json.loads(r)["code"] for r in bad], ["SPX-T258"] * 2)
        source.write_text(wide_source(8))
        self.check_execution(source, "wide")

    def check_execution(self, source, name):
        self.assertEqual(run(self.spx, "run", source).stdout, b"0\n")
        binary = self.tmp / (name + "-native")
        run(self.spx, "build", source, "--target", "native", "-o", binary)
        self.assertEqual(run(binary).stdout, b"0\n")
        web = self.tmp / (name + "-web")
        run(self.spx, "build", source, "--target", "web", "-o", web)
        runner = Path(__file__).resolve().parents[1] / "verify-web.mjs"
        self.assertEqual(run("node", runner, web, "0").stdout, b"0\n")
