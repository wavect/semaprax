"""Controls for source-bound body-proof trial captures."""

import importlib.util
import json
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "body_trial", Path(__file__).with_name("body_trial.py")
)
t = importlib.util.module_from_spec(spec)
spec.loader.exec_module(t)


def wire(doc):
    return (json.dumps(doc, sort_keys=True, separators=(",", ":")) + "\n").encode()


class BodyTrialControls(unittest.TestCase):
    def test_runtime_checks_cannot_replace_static_evidence(self):
        doc = dict(
            ok=True,
            diagnostics=[],
            warnings=[],
            verification=dict(
                assumptions=0,
                tier1_verified=2,
                tier3_runtime=0,
                total=2,
                timeout_ms=10000,
            ),
            obligations=[
                dict(kind=k, status="verified") for k in ("requires", "ensures")
            ],
        )
        self.assertTrue(t.vera_result(wire(doc), 0, "identity")["ok"])
        doc["verification"].update(tier1_verified=1, tier3_runtime=1)
        with self.assertRaises(ValueError):
            t.vera_result(wire(doc), 0, "identity")

    def test_repair_needs_both_decisions_and_original_witness(self):
        baseline = b"original"
        original = dict(
            schema="semaprax.body-proof.v1",
            compiler="compiler",
            tools={},
            graph="graph",
            source="source",
            rows=[],
            status="proved",
        )
        witness = {"args": [0], "result": 1}
        comparison = dict(
            status="breaking",
            rows=[
                dict(id="app.main", incomplete=[]),
                dict(
                    id="probe.score",
                    incomplete=[],
                    comparison=dict(witnesses=dict(added_result=witness)),
                ),
            ],
        )
        combined = dict(
            original,
            status="refuted",
            comparison=comparison,
            baseline=dict(source=t.m.k.sha256(baseline)),
        )

        def check():
            return t.repair_result(
                wire(combined), 3, "relaxed_post", original, baseline
            )

        self.assertEqual(check()["body"], "proved")
        witness["result"] = 0
        with self.assertRaises(ValueError):
            check()
        witness["result"] = 1
        comparison["status"] = "compatible"
        with self.assertRaises(ValueError):
            check()

    def test_matched_and_overflow_fixtures(self):
        vera, spx = t.fixtures("vera"), t.fixtures("semaprax")
        self.assertEqual(set(vera), set(t.MATCHED))
        self.assertEqual(set(spx), set(t.MATCHED) | {"overflow"})
        self.assertIn(b"if @Int.0 >= 0 then", vera["branch_good"])
        self.assertIn(b"x + 1", spx["overflow"])
        self.assertIn(b"ensures result > x", spx["overflow"])
        self.assertNotEqual(spx["branch_good"], spx["branch_bad"])

    def test_proof_binding_and_receipt(self):
        source = b"source"
        compiler = "sha256:compiler"
        rows = [
            dict(
                id=name,
                status="proved",
                obligations=[
                    dict(phase=phase, index=0, status="proved") for phase in phases
                ],
            )
            for name, phases in (
                ("probe.score", ("requires", "domain", "body", "ensures")),
                ("app.main", ("domain", "body", "ensures")),
            )
        ]

        def encoded(rows):
            full = wire(
                dict(
                    schema="semaprax.body-proof.v1",
                    status="proved",
                    source=t.m.k.sha256(source),
                    compiler=compiler,
                    rows=rows,
                )
            )
            compact = wire(
                dict(
                    schema="semaprax.compact-body-proof.v1",
                    status="proved",
                    receipt=t.m.k.sha256(full),
                    rows=[
                        [
                            row["id"],
                            row["status"],
                            [
                                [
                                    o["phase"],
                                    o["index"],
                                    o["status"],
                                    o.get("reason"),
                                    o.get("args"),
                                ]
                                for o in row["obligations"]
                            ],
                        ]
                        for row in rows
                    ],
                )
            )
            return full, compact

        full, compact = encoded(rows)
        self.assertEqual(
            t.report(full, compact, 0, 0, source, compiler, "identity")["status"],
            "proved",
        )
        for args in (
            (full, compact, 3, 0, source, compiler, "identity"),
            (full, compact, 0, 0, b"changed", compiler, "identity"),
            (full, compact, 0, 0, source, "sha256:changed", "identity"),
            (full, compact, 0, 0, source, compiler, "wrong_body"),
        ):
            with self.assertRaises(ValueError):
                t.report(*args)
        broken = json.loads(compact)
        broken["rows"][0][2].pop()
        with self.assertRaises(ValueError):
            t.report(full, wire(broken), 0, 0, source, compiler, "identity")
        missing = json.loads(json.dumps(rows))
        missing[0]["obligations"].pop()
        with self.assertRaises(ValueError):
            t.report(*encoded(missing), 0, 0, source, compiler, "identity")

    def test_refutation_requires_replay_and_canonical_witness(self):
        source, compiler = b"source", "sha256:compiler"
        score = [
            dict(phase=p, index=0, status="proved")
            for p in ("requires", "domain", "body", "ensures")
        ]
        score[-1].update(
            status="refuted",
            reason="postcondition",
            args=["1"],
            replay={
                "interpreter": "sha256:" + "a" * 64,
                "trace": "sha256:" + "b" * 64,
                "clause": "declaration:11:probe.score:expression:9:ensures.0",
            },
        )
        rows = [
            dict(id="probe.score", status="refuted", obligations=score),
            dict(
                id="app.main",
                status="proved",
                obligations=[
                    dict(phase=p, index=0, status="proved")
                    for p in ("domain", "body", "ensures")
                ],
            ),
        ]

        def check():
            full = wire(
                dict(
                    schema="semaprax.body-proof.v1",
                    status="refuted",
                    source=t.m.k.sha256(source),
                    compiler=compiler,
                    rows=rows,
                )
            )
            compact = wire(
                dict(
                    schema="semaprax.compact-body-proof.v1",
                    status="refuted",
                    receipt=t.m.k.sha256(full),
                    rows=[
                        [
                            r["id"],
                            r["status"],
                            [
                                [
                                    o["phase"],
                                    o["index"],
                                    o["status"],
                                    o.get("reason"),
                                    o.get("args"),
                                ]
                                for o in r["obligations"]
                            ],
                        ]
                        for r in rows
                    ],
                )
            )
            return t.report(full, compact, 3, 3, source, compiler, "wrong_body")

        check()
        score[-1]["args"] = ["01"]
        with self.assertRaises(ValueError):
            check()
        score[-1]["args"] = ["1"]
        del score[-1]["replay"]
        with self.assertRaises(ValueError):
            check()


if __name__ == "__main__":
    unittest.main()
