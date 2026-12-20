"""Offline controls for the fixed-specification benchmark."""

import copy
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("fixed_trial", HERE / "fixed_trial.py")
trial = importlib.util.module_from_spec(spec)
spec.loader.exec_module(trial)


def evidence():
    return dict(
        status="difference",
        arguments=["1234567"],
        predicted=["0", "1"],
        observations=[
            dict(
                revision=rev,
                interpreter="sha256:" + "a" * 64,
                outcome=dict(kind="returned", type="i64", value=v),
            )
            for rev, v in (("base", "0"), ("changed", "1"))
        ],
    )


class FixedTrial(unittest.TestCase):
    def test_only_weakening_changes_contract(self):
        base = trial.fixtures("base")
        for lang, marker in enumerate((b"  effects", b"\n{\n")):
            head = base[lang].split(marker)[0]
            for case in ("equal", "different", "repeat"):
                self.assertEqual(trial.fixtures(case)[lang].split(marker)[0], head)
            self.assertNotEqual(trial.fixtures("weaken")[lang].split(marker)[0], head)
        self.assertEqual(trial.fixtures("repeat"), trial.fixtures("different"))

    def test_both_interpreter_observations_required(self):
        good = evidence()
        self.assertEqual(trial.check_witness(good), good)
        for key, value in (
            ("arguments", ["0"]),
            ("predicted", ["1", "0"]),
            ("observations", good["observations"][:1]),
        ):
            with self.assertRaises(ValueError):
                trial.check_witness(dict(good, **{key: value}))
        for key, value in (("type", "bool"), ("value", "0"), ("kind", "failed")):
            bad = copy.deepcopy(good)
            bad["observations"][1]["outcome"][key] = value
            with self.assertRaises(ValueError):
                trial.check_witness(bad)

    def test_profiles_order_and_witness_binding(self):
        inputs = [trial.fixtures(case)[1] for case in trial.CASES]
        target = trial.TARGET
        digest = trial.m.k.sha256
        tools = dict(
            compiler="binary", ordinary="ordinary", fixed="fixed", symbolic="symbolic"
        )
        ordinary = dict(
            schema="semaprax.batch-preview.v1",
            authority="none",
            compiler="binary",
            tools={"batch.py": "ordinary"},
            baseline=digest(inputs[0]),
            rows=[
                [i, digest(inputs[i + 1]), code, index]
                for i, (code, index) in enumerate([(0, 0), (0, 1), (3, 2), (0, 1)])
            ],
            reports=[
                {},
                dict(
                    contracts=dict(status="compatible"),
                    before=dict(
                        status="proved", revision="base", source=digest(inputs[0])
                    ),
                    after=dict(
                        status="proved", revision="changed", source=digest(inputs[2])
                    ),
                ),
                dict(contracts=dict(status="breaking")),
            ],
        )
        fixed = dict(
            schema="semaprax.behavior-batch.v1",
            authority="none",
            batch=ordinary,
            tools={"behavior_batch.py": "fixed", "behavior_preview.py": "symbolic"},
            decisions=[0, 3, 3, 3],
            reasons=[None, target, target, target],
            reason_kinds=["none", "difference", "preview", "difference"],
            assessments=[
                dict(
                    status="clear",
                    comparisons={target: dict(status="no_difference_found")},
                ),
                dict(
                    status="refuted",
                    reason="difference",
                    comparisons={target: evidence()},
                ),
                dict(status="refuted", specification=[target]),
            ],
        )

        def check():
            short = dict(
                schema="semaprax.batch-decisions.v1",
                authority="none",
                full=digest(trial.wire(ordinary)),
                decisions=[0, 0, 3, 0],
            )
            brief = dict(
                schema="semaprax.behavior-decisions.v1",
                authority="none",
                full=digest(trial.wire(fixed)),
                decisions=fixed["decisions"],
                reasons=fixed["reasons"],
                reason_kinds=fixed["reason_kinds"],
            )
            return trial.validate(ordinary, fixed, short, brief, inputs, tools)

        self.assertEqual(check(), evidence())
        with (
            patch.dict(ordinary["reports"][1]["after"], revision="other"),
            self.assertRaises(ValueError),
        ):
            check()
        with patch.dict(fixed, decisions=[0, 3, 3, 0]), self.assertRaises(ValueError):
            check()
        with (
            patch.dict(fixed, reason_kinds=["none"] * 4),
            self.assertRaises(ValueError),
        ):
            check()
        ordinary["rows"][3][3] = 2
        with self.assertRaises(ValueError):
            check()

    def test_stale_capture_refused(self):
        with tempfile.TemporaryDirectory() as d:
            old = Path(d) / "old.json"
            old.write_bytes(b"{}")
            with (
                patch.object(trial, "run", return_value={}),
                patch.object(
                    trial.sys,
                    "argv",
                    [
                        "fixed_trial",
                        "--scratch",
                        d,
                        "--compiler",
                        "/example",
                        "--verify",
                        str(old),
                    ],
                ),
            ):
                self.assertEqual(trial.main(), 2)
