"""Verify the paired backend archive without executing the measured binaries."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).parent.resolve()))
import targets as t

PIN = "sha256:c00164b0e4a63dbe07e3690e71dcfe6e65df83b2677a4cf2b0055327ba6542b6"


class Targets(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        raw = (t.HERE / "targets.json").read_bytes()
        if t.c.digest(raw) != PIN:
            raise ValueError("unexpected archive")
        cls.archive = json.loads(raw)
        cls.rows = cls.archive["cases"]
        cls.enc = t.c.encoders()

    def test_pins(self):
        self.assertEqual(self.archive["schema"], "semaprax.intent-targets.v1")
        self.assertEqual(set(self.rows), set(t.CENTERS))
        tools = self.archive["tools"]
        for key, path in (
            ("driver", Path(t.__file__)),
            ("matrix", t.MATRIX),
            ("prior", t.HERE / "intent.json"),
        ):
            self.assertEqual(tools[key], t.c.digest(path.read_bytes()))
        self.assertEqual(tools["upstream"], t.s.UPSTREAM)
        for name, digest in tools["drivers"].items():
            self.assertEqual(digest, t.c.digest((t.HERE / name).read_bytes()))
        for row in self.rows.values():
            pins = row["matrix"]["receipt"]["tools"]
            for key, origin in (
                ("matrix", "matrix"),
                ("native", "clang"),
                ("wasm", "node"),
                ("compiler", "compiler"),
            ):
                self.assertEqual(pins[key], tools[origin])

    def test_all_twelve_calls_on_three_semaprax_backends(self):
        for case, x in t.CENTERS.items():
            row = self.rows[case]
            receipt = row["matrix"]["receipt"]
            self.assertEqual(receipt["mode"], "complete")
            self.assertEqual(
                receipt["decision"],
                "agreed_failure" if case == "faulty" else "agreed_return",
            )
            self.assertEqual(receipt["function"], "steps.step")
            self.assertEqual(receipt["source"], t.c.digest(t.fixture(case)[1]))
            self.assertEqual(row["provider"], t.c.measure(t.fixture(case)[1], self.enc))
            self.assertCountEqual(
                [r["arguments"] for r in receipt["rows"]],
                [[str(x + i)] for i in (-1, 0, 1)],
            )
            for call in receipt["rows"]:
                v = int(call["arguments"][0])
                self.assertEqual(call["kind"], "candidate" if v == x else "control")
                expected = (
                    {"failure": "requires"}
                    if v != x
                    else {"failure": "ensures"}
                    if case == "faulty"
                    else {"returned": str(x + 1)}
                )
                self.assertEqual(
                    call["lanes"],
                    {
                        k: dict(status="observed", outcome=expected)
                        for k in ("native", "wasm", "interpreter")
                    },
                )

    def test_emitted_programs_and_precise_boundaries(self):
        for case, x in t.CENTERS.items():
            calls = self.rows[case]["intent"]
            self.assertEqual(set(calls), {str(x + i) for i in (-1, 0, 1)})
            for key, entry in calls.items():
                v = int(key)
                self.assertEqual(
                    entry["source"], t.c.measure(t.entry(case, v), self.enc)
                )
                self.assertEqual(set(entry["artifacts"]), {"rs", "js", "wasm"})
                lanes = entry["lanes"]
                body = v if case == "faulty" else v + 1
                self.assertEqual(
                    lanes["wasm"], dict(exit=0, outcome=dict(returned=str(body)))
                )
                if v != x or case == "faulty":
                    failure = dict(failure="requires" if v != x else "ensures")
                    rust = dict(exit=101, outcome=failure)
                    js = dict(exit=1, outcome=failure)
                else:
                    rust = js = dict(exit=0, outcome=dict(returned=str(body)))
                if case == "precision" and v >= x:
                    js = dict(exit=0, outcome=dict(returned=str(2**53)))
                self.assertEqual(lanes["rust"], rust)
                self.assertEqual(lanes["js"], js)
                if v == x:
                    solver = entry["solver"]
                    self.assertEqual(
                        (solver["exit"], solver["verified"], solver["unverified"]),
                        (1, 2, 1 if case == "weak" else 2),
                    )

    def test_same_body_different_contract(self):
        for a, b in zip(t.fixture("weak"), t.fixture("exact"), strict=True):
            self.assertEqual(a, b.replace(b"    ensures result == x + 1\n", b""))
        weak = self.rows["weak"]["mutation"]
        exact = self.rows["exact"]["mutation"]
        for row in (weak, exact):
            self.assertEqual(row["receipt"]["passed"], 1)
            self.assertEqual(row["receipt"]["mutations"]["attempted"], 7)
        self.assertEqual(weak["exit"], 3)
        self.assertEqual(weak["verdict"]["outcome"], "survivor")
        self.assertEqual(
            weak["verdict"]["witness"],
            dict(
                case_index=0,
                actual="40003",
                alternate="40002",
                arguments=[dict(name="x", value="40002")],
            ),
        )
        self.assertEqual(weak["receipt"]["mutations"]["survived"], 3)
        self.assertEqual(exact["exit"], 0)
        self.assertEqual(exact["receipt"]["mutations"]["by_clause"], {"0": 4, "1": 3})
        self.assertEqual(
            self.rows["faulty"]["mutation"]["verdict"]["outcome"], "counterexample"
        )

    def test_full_and_compact_bytes(self):
        for row in self.rows.values():
            for kind in ("mutation", "matrix"):
                report = row[kind]
                for output, field in (("full", "receipt"), ("brief", "verdict")):
                    self.assertEqual(
                        report[output], t.c.measure(t.s.encode(report[field]), self.enc)
                    )
                self.assertEqual(
                    report["verdict"]["evidence"], report["full"]["sha256"]
                )
                for key in ("bytes", *self.enc):
                    self.assertLess(report["brief"][key], report["full"][key])

    def test_selective_recovery_counts_both_responses(self):
        for kind, token, totals in (
            ("matrix", "o200k_base", (5523, 361, 1738)),
            ("matrix", "cl100k_base", (5391, 355, 1697)),
            ("mutation", "o200k_base", (1211, 519, 1160)),
            ("mutation", "cl100k_base", (1184, 503, 1127)),
        ):
            reports = [row[kind] for row in self.rows.values()]
            full = sum(r["full"][token] for r in reports)
            brief = sum(r["brief"][token] for r in reports)

            def flagged(r):
                return (
                    r["exit"] != 0
                    if kind == "mutation"
                    else r["receipt"]["decision"] != "agreed_return"
                )

            recovered = brief + sum(r["full"][token] for r in reports if flagged(r))
            self.assertEqual((full, brief, recovered), totals)
            self.assertLess(recovered, full)
            self.assertGreater(brief + full, full)
