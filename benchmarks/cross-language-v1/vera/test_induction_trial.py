import copy
import importlib.util
import json
from pathlib import Path
import unittest

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "induction_trial", HERE / "induction_trial.py"
)
trial = importlib.util.module_from_spec(spec)
spec.loader.exec_module(trial)


class TrialTests(unittest.TestCase):
    def setUp(self):
        self.data = json.loads((HERE / "induction-local.json").read_bytes())
        self.rows = self.data["observations"]["semaprax"]

    def check(self, case):
        trial.coverage(
            self.rows[case],
            case,
            trial.fixtures("semaprax")[case],
            self.data["tools"]["compiler"],
        )

    def test_inventory(self):
        self.assertEqual(set(self.rows), set(trial.SEMAPRAX))
        for case in trial.SEMAPRAX:
            self.check(case)
        for case, observed in self.data["observations"]["vera"].items():
            stripped = {k: v for k, v in observed.items() if k != "execution"}
            self.assertEqual(
                trial.vera_result(
                    json.dumps(stripped).encode(), stripped["exit"], case
                ),
                stripped,
            )

    def test_tier3_is_distinct(self):
        obs = self.data["observations"]["vera"]["reset"]
        for item in obs["obligations"]:
            if item["kind"] == "decreases":
                item["status"] = "verified"
        with self.assertRaises(ValueError):
            trial.vera_result(json.dumps(obs).encode(), 0, "reset")

    def test_misbound_component(self):
        self.rows["mutual"]["functions"][1]["component"].pop()
        with self.assertRaises(ValueError):
            self.check("mutual")
        self.rows["bad_step"]["functions"][0]["replay"]["failure"]["sites"].pop()
        with self.assertRaises(ValueError):
            self.check("bad_step")
        self.rows["stuck"]["functions"][1]["obligations"][-2]["args"] = ["0"]
        with self.assertRaises(ValueError):
            self.check("stuck")

    def test_compact_row_cannot_drop_decrease(self):
        doc = self.rows["good"]
        rows = []
        for i, r in enumerate(doc["functions"]):
            obs = []
            for ob in r["obligations"]:
                slot = [ob[k] for k in ("phase", "index", "status", "reason", "args")]
                if "target" in ob:
                    slot.extend([1, ob["clause"]])
                obs.append(slot)
            rows.append([r["id"], "proved", r["rank"], [i], None, [], obs, None])
        full = json.dumps(doc).encode()
        view = dict(
            schema="semaprax.compact-induction.v1",
            status="proved",
            functions=rows,
            full=trial.m.k.sha256(full),
            runtime_limits_proved=False,
        )

        def verify(v):
            trial.report(full, json.dumps(v).encode(), 0, 0, "good")

        verify(view)
        for field, value in (("runtime_limits_proved", True), ("full", "stale")):
            with self.assertRaises(ValueError):
                verify(dict(view, **{field: value}))
        for index in (-1, True, 2):
            altered = copy.deepcopy(view)
            altered["functions"][1][3] = [index]
            with self.assertRaises(ValueError):
                verify(altered)
        rows[1][6].pop(-2)
        with self.assertRaises(ValueError):
            verify(view)
