"""Offline checks on synthetic records. No row here came from a model."""

import contextlib
import copy
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import calibrate as c  # noqa: E402

PIN = "0" * 64
TOPICS = dict(
    cal_a=("calibration", "contracts", "alpha beta gamma delta"),
    cal_b=("calibration", "diagnostics", "epsilon zeta eta theta"),
    held_contract=("held_out", "contracts", "iota kappa lambda mu"),
    held_owner=("held_out", "ownership", "nu xi omicron pi"),
    held_edit=("held_out", "application_edits", "rho sigma tau upsilon"),
    held_diag=("held_out", "diagnostics", "phi chi psi omega"),
)


def draft(root):
    def put(name, value):
        (root / name).write_text(value, encoding="utf-8")
        return dict(file=name)

    tasks = [
        dict(
            id=task,
            split=split,
            family=f"family_{task}",
            category=category,
            prompt=put(f"{task}.txt", f"{words} {words[::-1]} {task} synthetic words"),
            withheld_markers=[f"withheld-case-{task}"],
        )
        for task, (split, category, words) in TOPICS.items()
    ]
    chosen = dict(schema=c.TASKS, basis="synthetic fixture", tasks=sorted(TOPICS))
    return dict(
        schema=c.DRAFT,
        environment=dict(
            client="synthetic 1",
            settings=dict(max_turns=1),
            system_prompt=put("system.txt", "Return source only."),
            toolchain=[dict(name="semaprax", version="test", sha256=PIN)],
            tools=[],
            skills=[],
        ),
        models=[
            dict(id="tiny", revision="tiny-1", size="small"),
            dict(id="big", revision="big-1", size="large"),
        ],
        ladder=[
            dict(level="task_only", guidance=None),
            dict(level="hint", guidance=put("hint.txt", "Format it.")),
            dict(level="compact", guidance=put("compact.txt", "Compact rules. " * 4)),
            dict(level="full", guidance=put("full.txt", "Every rule there is. " * 9)),
        ],
        task_selection=put("selection.txt", json.dumps(chosen)),
        tasks=tasks,
        repetitions=dict(calibration=2, held_out=2),
        thresholds=dict(
            stage="raw", min_success_bps=7500, min_lower_bps=3000, max_refusal_bps=0
        ),
        order_seed="synthetic",
    )


def verdict(raw=True, formatted=True):
    def stage(ok):
        rest = "passed" if ok else "not_run"
        return dict(compile="passed" if ok else "failed", public=rest, withheld=rest)

    return dict(raw=stage(raw), formatted=stage(formatted))


def record(cell, ok):
    return dict(
        cell=cell["cell"],
        kind="first",
        session="session " + cell["cell"],
        reported_model=cell["revision"],
        prompt_sha256=cell["prompt_sha256"],
        repair_prompt=None,
        parent_sha256=None,
        tools=[],
        skills=[],
        tool_calls=[],
        status="answered",
        answer="synthetic " + cell["cell"],
        input_tokens=100 * (1 + c.LEVELS.index(cell["level"])),
        output_tokens=50,
        latency_ms=10,
        verdict=verdict(ok, ok),
        failure=None if ok else "syntax",
    )


def bank(plan, ok):
    keys = ("phase", "plan", "selection", "environment")
    return dict(
        schema=c.BANK,
        attempts=[record(cell, ok(cell)) for cell in plan["cells"]],
        **{key: plan[key] for key in keys},
    )


def enough(cell):
    """The small model needs the hint and the large one needs nothing."""
    return cell["model"] == "big" or cell["level"] != "task_only"


class Calibration(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.draft = draft(self.root)
        self.study = self.freeze()
        self.cal = bank(c.schedule(self.study, "calibration"), enough)

    def freeze(self, value=None):
        path = self.root / "draft.json"
        path.write_bytes(c._encode(value or self.draft))
        return c.load_plan(path, freezing=True)

    def select(self, value=None):
        return c.select(self.study, c._encode(value or self.cal))[0]

    def held(self, ok=enough):
        selection = self.select()
        return selection, bank(c.schedule(self.study, "held_out", selection), ok)

    def evaluate(self, selection, held):
        return c.evaluate(
            self.study, c._encode(self.cal), c._encode(selection), c._encode(held)
        )

    def refuses(self, reason, call, *args):
        with self.assertRaisesRegex(ValueError, reason):
            call(*args)

    def first(self, value, level="hint", model="tiny"):
        return next(
            a for a in value["attempts"] if f"/{model}/" in a["cell"] and level in a["cell"]
        )

    def test_shortest_sufficient_level_and_matched_savings(self):
        selection, held = self.held()
        self.assertEqual(
            {m["model"]: m["selected"] for m in selection["models"]},
            dict(tiny="hint", big="task_only"),
        )
        levels = {a["cell"].split("/")[3] for a in held["attempts"]}
        self.assertEqual(levels, {"task_only", "hint", "full"})
        report = self.evaluate(selection, held)
        self.assertEqual(report["authority"], "advisory")
        self.assertEqual(report["training_exposure"], "unknown")
        self.assertEqual(len(report["attempts"]), len(held["attempts"]))
        tiny = report["models"][0]
        self.assertEqual(tiny["result"], "confirmed")
        total = tiny["savings"]["first_attempt"]["total"]
        # Eight attempts per arm at 250 and 450 tokens.
        self.assertEqual((total["selected_tokens"], total["full_tokens"]), (2000, 3600))

    def test_held_out_failure_does_not_move_the_selection(self):
        selection, held = self.held(lambda cell: cell["level"] == "full")
        report = self.evaluate(selection, held)
        self.assertEqual(
            [(m["selected"], m["result"]) for m in report["models"]],
            [("hint", "not_confirmed"), ("task_only", "not_confirmed")],
        )
        tiny = report["models"][0]
        self.assertEqual(tiny["levels"][0]["failures"], dict(syntax=8))
        self.assertEqual(tiny["savings"]["including_repair"]["status"], "refused")

    def test_no_sufficient_level_stops_before_held_out(self):
        selection = self.select(
            bank(c.schedule(self.study, "calibration"), lambda cell: False)
        )
        self.assertEqual([m["selected"] for m in selection["models"]], [None, None])
        self.refuses(
            "no model", c.schedule, self.study, "held_out", selection
        )

    def test_formatting_and_repair_never_earn_first_attempt_credit(self):
        for row in self.cal["attempts"]:
            if "/tiny/" in row["cell"] and "task_only" in row["cell"]:
                row |= dict(verdict=verdict(False, True), failure="formatting")
        parent = self.first(self.cal, "task_only")
        prompt = "Return one canonical file."
        self.cal["attempts"].append(
            parent
            | dict(
                kind="repair",
                session="repair",
                repair_prompt=prompt,
                prompt_sha256=c.digest(prompt.encode()),
                parent_sha256=c.digest(parent["answer"].encode()),
                verdict=verdict(),
                failure=None,
            )
        )
        tiny = self.select()["models"][0]
        row = tiny["levels"][0]
        self.assertEqual(tiny["selected"], "hint")
        self.assertEqual((row["raw"]["success"], row["formatting_recovered"]), (0, 4))
        self.assertEqual(row["repair"]["eligible"], 4)
        self.assertEqual(row["repair"]["raw_success"], 1)

    def test_missing_usage_refuses_savings_but_keeps_outcomes(self):
        selection, held = self.held()
        self.first(held)["input_tokens"] = None
        tiny, big = self.evaluate(selection, held)["models"]
        self.assertEqual(tiny["result"], "confirmed")
        self.assertIsNone(tiny["levels"][0]["input_tokens"])
        self.assertEqual(
            tiny["savings"]["first_attempt"],
            dict(status="refused", reason="missing usage"),
        )
        self.assertEqual(big["savings"]["first_attempt"]["status"], "measured")

    def test_refusals_stay_in_the_denominator(self):
        states = dict.fromkeys(c.CHECKS, "not_run")
        self.first(self.cal).update(
            status="refused",
            answer=None,
            failure="refusal",
            verdict=dict(raw=states, formatted=dict(states)),
        )
        tiny = self.select()["models"][0]
        self.assertEqual(tiny["selected"], "compact")
        self.assertEqual(tiny["levels"][1]["attempts"], 4)
        self.assertEqual(tiny["levels"][1]["refused"], 1)

    def test_unmatched_records_are_refused(self):
        skill = [dict(name="semaprax", sha256=PIN)]
        for change, reason in (
            (dict(reported_model="tiny-2"), "model revision"),
            (dict(reported_model=None), "model revision"),
            (dict(skills=skill), "undeclared tool or skill"),
            (dict(tools=skill), "undeclared tool or skill"),
            (dict(tool_calls=["shell"]), "undeclared tool"),
            (dict(prompt_sha256=PIN), "independent first attempt"),
            (dict(session=self.cal["attempts"][1]["session"]), "session reused"),
            (dict(failure="syntax"), "failure must be"),
            (dict(verdict=verdict(True, False)), "formatting changed"),
        ):
            with self.subTest(change=change):
                value = copy.deepcopy(self.cal)
                row = value["attempts"][0]
                row |= dict(verdict=verdict(), failure=None) | change
                self.refuses(reason, self.select, value)
        value = copy.deepcopy(self.cal)
        value["attempts"].pop()
        self.refuses("omits 1 attempts", self.select, value)

    def test_stale_selection_and_shared_sessions_are_refused(self):
        selection, held = self.held()
        held["attempts"][0]["session"] = self.cal["attempts"][0]["session"]
        self.refuses("calibration session", self.evaluate, selection, held)
        selection["models"][0]["selected"] = "full"
        self.refuses("does not replay", self.evaluate, selection, held)

    def test_contamination_controls(self):
        prompt = (self.root / "held_edit.txt").read_text()
        for file, value, reason in (
            ("cal_a.txt", prompt, "resembles"),
            ("full.txt", "Every rule there is. " * 9 + prompt, "guidance repeats"),
            ("compact.txt", "Compact rules WITHHELD-case-held_diag here.", "marker"),
        ):
            with self.subTest(file=file):
                value_before = (self.root / file).read_text()
                (self.root / file).write_text(value)
                self.refuses(reason, self.freeze)
                (self.root / file).write_text(value_before)
        value = copy.deepcopy(self.draft)
        value["tasks"][0]["family"] = value["tasks"][2]["family"]
        self.refuses("family crosses", self.freeze, value)
        value = copy.deepcopy(self.draft)
        value["models"][0]["size"] = "large"
        self.refuses("small model", self.freeze, value)

    def test_reference_cannot_leave_the_study_directory(self):
        for path in ("../system.txt", r"..\system.txt", "C:/system.txt"):
            with self.assertRaisesRegex(ValueError, "inside the plan"):
                c.reference({"file": path}, self.root, "prompt", True)
        if sys.platform != "win32":
            (self.root / "link").symlink_to(self.root, target_is_directory=True)
            with self.assertRaisesRegex(ValueError, "inside the plan"):
                c.reference({"file": "link/system.txt"}, self.root, "prompt", True)

    def test_command_line_replay(self):
        def run(*args):
            quiet = io.StringIO()
            with contextlib.redirect_stdout(quiet), contextlib.redirect_stderr(quiet):
                return c.main([str(a) for a in args])

        at = self.root.joinpath
        self.assertEqual(run("freeze", at("draft.json"), "--out", at("plan.json")), 0)
        at("cal.json").write_bytes(c._encode(self.cal))
        pick = ("select", at("plan.json"), "--calibration", at("cal.json"))
        self.assertEqual(run(*pick, "--out", at("pick.json")), 0)
        self.assertEqual(run(*pick, "--verify", at("pick.json")), 0)
        at("held.json").write_bytes(c._encode(self.held()[1]))
        prior = ("--calibration", at("cal.json"), "--selection", at("pick.json"))
        plan = ("schedule", at("plan.json"), "--phase")
        self.assertEqual(run(*plan, "held_out", "--out", at("s.json")), 2)
        self.assertEqual(run(*plan, "held_out", *prior, "--out", at("s.json")), 0)
        final = ("evaluate", at("plan.json"), *prior, "--held-out", at("held.json"))
        self.assertEqual(run(*final, "--out", at("report.json")), 0)
        self.assertEqual(run(*final, "--verify", at("report.json")), 0)
        # A second evaluation may not replace the first.
        self.assertEqual(run(*final, "--out", at("report.json")), 2)
        at("hint.txt").write_text("Changed.")
        self.assertEqual(run(*final, "--verify", at("report.json")), 2)


if __name__ == "__main__":
    unittest.main()
