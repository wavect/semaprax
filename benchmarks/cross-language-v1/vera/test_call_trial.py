import copy
import importlib.util
import json
from pathlib import Path
import unittest

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("call_trial", HERE / "call_trial.py")
trial = importlib.util.module_from_spec(spec)
spec.loader.exec_module(trial)


def wire(value):
    return json.dumps(value, sort_keys=True).encode()


class CallTrialTests(unittest.TestCase):
    def setUp(self):
        self.data = json.loads((HERE / "call-local.json").read_bytes())
        self.rows = self.data["observations"]["semaprax"]

    def validate(self, case, doc):
        trial.coverage(
            doc, case, trial.fixtures("semaprax")[case], self.data["tools"]["compiler"]
        )

    def test_receipt_and_replay(self):
        for case, doc in self.rows.items():
            self.validate(case, doc)
        doc = self.rows["bad_argument"]
        full = wire(doc)
        compact = dict(
            schema="semaprax.compact-call-proof.v1",
            status="refuted",
            full=trial.m.k.sha256(full),
            templates=[],
            functions=[],
        )
        for row in doc["functions"]:
            obs = []
            for ob in row["obligations"]:
                record = [ob[k] for k in ("phase", "index", "status", "reason", "args")]
                if "replay" in ob:
                    record.append(
                        [
                            "interpreter_trace",
                            [0, 1],
                            "requires",
                            0,
                            ob["replay"]["clause"],
                            "semaprax.contract.v1",
                            1,
                            ["declaration:8:app.main:expression:9:body.tail"],
                        ]
                    )
                obs.append(record)
            compact["functions"].append(
                [
                    row["id"],
                    row["status"],
                    [1] if row["dependencies"] else [],
                    obs,
                    None,
                ]
            )
        self.assertEqual(trial.report(full, wire(compact), 3, 3, "bad_argument"), doc)
        for data, code in [(full + b" ", 3), (full, 4)]:
            with self.assertRaises(ValueError):
                trial.report(data, wire(compact), 3, code, "bad_argument")
        for refs in ([0], [-1], [True], [2]):
            bad = copy.deepcopy(compact)
            bad["functions"][0][2] = refs
            with self.assertRaises(ValueError):
                trial.report(full, wire(bad), 3, 3, "bad_argument")

    def test_missing_replay_or_duplicate_obligations(self):
        for duplicate in (True, False):
            doc = copy.deepcopy(self.rows["bad_argument"])
            items = doc["functions"][0]["obligations"]
            if duplicate:
                items.append(items[1])
            else:
                del items[1]["replay"]
            full = wire(doc)
            compact = wire(
                dict(
                    schema="semaprax.compact-call-proof.v1",
                    status="refuted",
                    full=trial.m.k.sha256(full),
                    functions=[],
                    templates=[],
                )
            )
            with self.assertRaises(ValueError):
                trial.report(full, compact, 3, 3, "bad_argument")

    def test_repeated_site_and_event_order(self):
        for field in ("sites", "events"):
            doc = copy.deepcopy(self.rows["repeated"])
            replay = doc["functions"][0]["obligations"][1]["replay"]
            if field == "sites":
                replay["failure"]["sites"] = [
                    "declaration:8:app.main:expression:14:body.tail.left"
                ]
            else:
                replay["events"] = self.rows["bad_argument"]["functions"][0][
                    "obligations"
                ][1]["replay"]["events"]
            with self.assertRaises(ValueError):
                self.validate("repeated", doc)

    def test_vera_repeated_positions(self):
        reported = self.data["observations"]["vera"]["repeated"]
        doc = copy.deepcopy(reported)
        sites = doc.pop("call_locations")
        calls = [row for row in doc["obligations"] if row["kind"] == "call_pre"]
        for row, site in zip(calls, sites, strict=True):
            row["location"] = site
        doc["diagnostics"][0]["location"] = sites[-1]
        self.assertEqual(
            trial.vera_result(wire(doc), 1, "repeated")["call_locations"], sites
        )
        calls[1]["location"] = sites[0]
        with self.assertRaisesRegex(ValueError, "site drift"):
            trial.vera_result(wire(doc), 1, "repeated")

    def test_wrong_specialization_and_wrong_mode(self):
        doc = self.rows["generic_bad"]
        for field in ("mode", "phase"):
            altered = copy.deepcopy(doc)
            replay = altered["functions"][1]["obligations"][-1]["replay"]
            if field == "mode":
                replay["mode"] = "checked_graph_only"
            else:
                replay["failure"]["phase"] = "requires"
            with self.assertRaises(ValueError):
                self.validate("generic_bad", altered)
        doc["templates"][0]["instances"].pop()
        with self.assertRaises(ValueError):
            self.validate("generic_bad", doc)
