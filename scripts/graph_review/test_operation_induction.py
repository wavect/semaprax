"""Offline controls for the bounded induction comparison.

The countdown graph below is written by hand. Its receipts come from the
production induction solver and its outcomes from the concrete evaluator. The
compiler, verifier process, interpreter and backends are replaced, so these
tests are no evidence about a toolchain.
"""

from contextlib import contextmanager
from copy import deepcopy
from dataclasses import replace
import importlib.util
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

HAS_SOLVER = importlib.util.find_spec("z3") is not None
if HAS_SOLVER:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import z3

    import operation_induction as induct

FILE = Path(__file__).resolve()
DOWN, MAIN = "lib.down", "app.main"
# First argument and decrement of the countdown in each modeled row.
COUNTDOWNS = {
    "down-base": (0, 1),
    "down-step": (3, 1),
    "down-requires": (3, 2),
    "down-limit": (3, 0),
}


def expression(kind, type_id="i64", **fields):
    return dict(kind=kind, type_id=type_id, ownership_mode="value", **fields)


def number(value):
    return expression("int", value=str(value))


def place(name):
    return expression("place", place=dict(root=name, projections=[]))


def binary(op, left, right, type_id="bool", **fields):
    return expression("binary", type_id, op=op, left=left, right=right, **fields)


def call(site, argument):
    return expression("call", id=site, callee=DOWN, args=[argument])


def function(key, params, requires, body):
    result = key + ".result"
    ensures = binary("==", place(result), number(0), id=key + ".ensures")
    return dict(
        id=key,
        kind="function",
        effects=[],
        params=[dict(id=p, type_id="i64", ownership_mode="value") for p in params],
        return_type_id="i64",
        result=dict(id=result, type_id="i64", ownership_mode="value"),
        result_id=result,
        requires_graph=requires,
        ensures_graph=[ensures],
        body=body,
    )


def countdown(row):
    """Build the checked functions for one row, and tie them to its source."""
    start, step = COUNTDOWNS[row.name]
    source = induct.render(row).decode()
    recursive = f"down(x - {step})" if step else "down(x)"
    for text in (f"down({start})", recursive, "if x == 0 { 0 }"):
        if source.count(text) != 1:
            raise AssertionError(f"update the countdown graph: {text}")
    x = place("x")
    argument = binary("-", x, number(step), "i64") if step else x
    body = expression(
        "if",
        condition=binary("==", x, number(0)),
        then=number(0),
        **{"else": call("down.call", argument)},
    )
    requires = [binary(">=", x, number(0), id="down.requires")]
    return {
        DOWN: function(DOWN, ["x"], requires, body),
        MAIN: function(MAIN, [], [], call("main.call", number(start))),
    }


def concrete(nodes, root=MAIN, args=()):
    worker = induct.ScalarRecorder(nodes)
    return induct.call_eval.evaluate(nodes, root, list(args), worker=worker)


def solve(nodes, source, graph, compiler):
    """Issue a receipt from the production solver without its subprocess."""

    def replay(key, args):
        try:
            result = concrete(nodes, key, args)
        except induct.induction_replay.Limit:
            return None
        if result["failure"] is None:
            return None
        return dict(failure=result["failure"], status=result["outcome"]["status"])

    rows = induct.induction.solve(nodes, replay)
    receipt = dict(
        schema="semaprax.graph-contract-check.v1",
        engine="induction",
        runtime_limits_proved=False,
        status=induct.prove_calls.worst(r["status"] for r in rows),
        functions=rows,
        input=dict(
            source=induct.review.digest(source),
            graph=induct.review.digest(induct.review.encode(graph)),
            revision=graph["revision"],
            compiler=compiler,
        ),
        tools=dict(solver="fixture"),
        limits=dict(timeout_ms=1000),
    )
    return induct.review.decode(induct.review.encode(receipt))


def unchanged(*_):
    pass


@unittest.skipUnless(HAS_SOLVER, "local z3-solver required")
class Fixture(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="induction-test-")
        self.addCleanup(work.cleanup)
        self.scratch = Path(work.name)
        # No test may start a compiler, verifier, host or other process.
        child = patch.object(subprocess, "Popen", side_effect=AssertionError)
        child.start()
        self.addCleanup(child.stop)
        self.checker = SimpleNamespace(
            compiler=FILE, binary=induct.regression.file_digest(FILE), hosts={}
        )

    def receipt(self, name):
        row = induct.BY_NAME[name]
        nodes, source = countdown(row), induct.render(row)
        graph = dict(revision="pin:" + row.name)
        return nodes, source, solve(nodes, source, graph, self.checker.binary)

    @contextmanager
    def tools(self, name, *, receipt=unchanged, trace=unchanged):
        """Replace the external tools. Hooks change what one of them reports."""
        nodes, source, proof = self.receipt(name)
        receipt(proof)
        wire = induct.review.encode(proof)
        graph = induct.review.encode(dict(revision="pin:" + name))

        def prove(_compiler, _scratch, _row, _source, prior=None):
            if prior is not None and prior != wire:
                raise induct.Refused("stale receipt")
            return wire, induct.review.decode(wire)

        def interpret(_checker, _work, actual, revision):
            self.assertEqual((actual, revision), (source, "pin:" + name))
            result = deepcopy(concrete(nodes))
            trace(result["outcome"], result["events"])
            return result["outcome"], result["events"]

        limit = dict(outcome=dict(kind="fuel_exhausted"))
        with (
            patch.object(
                induct.review,
                "compile_snapshot",
                return_value=(graph, self.checker.binary),
            ),
            patch.object(induct, "prove", prove),
            patch.object(induct, "load", return_value=(nodes, None)),
            patch.object(induct, "trace", interpret),
            patch.object(induct.regression, "evaluate", return_value=limit),
        ):
            yield

    def execute(self, name, *, row=None, **hooks):
        with self.tools(name, **hooks):
            return induct.execute(
                self.checker, self.scratch, row or induct.BY_NAME[name]
            )

    def differences(self, name, **options):
        (record,) = self.execute(name, **options)
        self.assertEqual(
            record["status"], "disagreement" if record["differences"] else "agreed"
        )
        return record["differences"]


class Inventory(Fixture):
    def test_current_rows_are_complete(self):
        table = induct.check()
        self.assertEqual(table["problems"], [])
        self.assertTrue(table["supported"])
        self.assertLessEqual(induct.REPRESENTATIVES, induct.BY_NAME.keys())
        self.assertNotIn("down-limit", induct.REPRESENTATIVES)

    def test_every_required_shape_needs_a_row(self):
        for profile, tags in induct.REQUIRED.items():
            for tag in sorted(tags):
                with self.subTest(profile=profile, tag=tag):
                    rows = [
                        r
                        for r in induct.CASES
                        if r.profile != profile or tag not in r.covers
                    ]
                    self.assertIn(
                        f"missing row {profile}:{tag}", induct.check(rows)["problems"]
                    )

    def test_removing_one_case_is_reported(self):
        for name, shape in (
            ("reset-step", "scalar:components"),
            ("mutual-ensures", "scalar:ensures-failure"),
            ("down-overflow", "scalar:arithmetic-failure"),
            ("down-limit", "scalar:runtime-limit"),
            ("grid-overflow", "variant:arithmetic-failure"),
            ("grid-stalled", "variant:stalled"),
        ):
            with self.subTest(name=name):
                rows = [r for r in induct.CASES if r.name != name]
                self.assertEqual(
                    induct.check(rows)["problems"], ["missing row " + shape]
                )

    def test_mutual_cycle_keeps_a_returning_proof(self):
        rows = [r for r in induct.CASES if r.name != "mutual-step"]
        self.assertIn("missing returning mutual cycle", induct.check(rows)["problems"])
        # The failing and stalled cycles share its tag and would hide its loss.
        self.assertTrue(
            any(
                r.proof == "proved" and {"mutual", "step"} <= r.covers
                for r in induct.CASES
            )
        )

    def test_malformed_rows_are_reported(self):
        row = induct.BY_NAME["down-step"]
        for changed, problem in (
            (replace(row, covers=row.covers | {"other"}), "stale row scalar:other"),
            (replace(row, site=(DOWN, "body")), "invalid failure site down-step"),
            (replace(row, entry=(("down(9)", "down(1)"),)), "fixture drift in down-step"),
        ):
            with self.subTest(problem=problem):
                rows = [changed if r is row else r for r in induct.CASES]
                self.assertEqual(induct.check(rows)["problems"], [problem])
        self.assertIn(
            "duplicate case name", induct.check((*induct.CASES, row))["problems"]
        )


class Comparison(Fixture):
    def test_unchanged_rows_agree(self):
        for name in ("down-base", "down-step", "down-requires"):
            with self.subTest(name=name):
                self.assertEqual(self.differences(name), [])

    def test_wrong_value_is_found(self):
        row = replace(induct.BY_NAME["down-step"], expected=1)
        self.assertEqual(
            self.differences("down-step", row=row),
            ["evaluator.value", "interpreter.value"],
        )
        self.assertEqual(
            self.differences(
                "down-step", trace=lambda outcome, _: outcome.update(value=1)
            ),
            ["interpreter.value"],
        )

    def test_wrong_failure_is_found(self):
        row = replace(induct.BY_NAME["down-requires"], expected=induct.ENSURES)
        self.assertEqual(
            self.differences("down-requires", row=row),
            ["evaluator.status", "interpreter.status", "proof.replay"],
        )

        def code(outcome, _):
            outcome["status"]["code"] = 2

        def returned(outcome, _):
            outcome.clear()
            outcome.update(kind="returned", value=0)

        def retryable(outcome, _):
            outcome["status"]["retryable"] = True

        for trace, expected in (
            (code, ["interpreter.status", "interpreter.full_status"]),
            (returned, ["interpreter.kind"]),
            (retryable, ["interpreter.full_status"]),
        ):
            with self.subTest(expected=expected):
                self.assertEqual(
                    self.differences("down-requires", trace=trace), expected
                )

    def test_moved_failure_site_is_found(self):
        row = replace(induct.BY_NAME["down-requires"], site=(DOWN, "ensures"))
        self.assertEqual(
            self.differences("down-requires", row=row), ["evaluator.site"]
        )

        def moved(_, events):
            events[-1]["clause"] = "down.other"

        self.assertEqual(
            self.differences("down-requires", trace=moved), ["interpreter.events"]
        )

    def test_backend_value_and_status_are_compared(self):
        self.checker.hosts = dict(native=FILE)
        failed = induct.backends.failed
        for name, actual, status, expected in (
            ("down-step", dict(kind="returned", value=0), "agreed", []),
            (
                "down-step",
                dict(kind="returned", value=1),
                "disagreement",
                ["native.value"],
            ),
            ("down-requires", failed(*induct.REQUIRES), "agreed", []),
            (
                "down-requires",
                failed(*induct.ENSURES),
                "disagreement",
                ["native.status"],
            ),
            (
                "down-requires",
                dict(kind="returned", value=0),
                "disagreement",
                ["native.kind"],
            ),
            ("down-step", dict(kind="malformed"), "malformed", []),
            ("down-step", dict(kind="timeout"), "timeout", []),
        ):
            with (
                self.subTest(name=name, actual=actual),
                patch.object(induct.backends, "execute", return_value=actual),
            ):
                interpreter, native = self.execute(name)
                self.assertEqual(interpreter["status"], "agreed")
                self.assertEqual(native["status"], status)
                self.assertEqual(native["differences"], expected)

    def test_row_cannot_claim_an_unobserved_shape(self):
        row = induct.BY_NAME["down-step"]
        row = replace(row, covers=row.covers | {"mutual"})
        self.assertEqual(self.differences("down-step", row=row), ["coverage.mutual"])

    def test_wrong_step_model_is_found(self):
        original = induct.induction_terms.lower

        def value(nodes, key, **options):
            terms, edges = original(nodes, key, **options)
            terms.body = terms.body[0] + 1, terms.body[1]
            return terms, edges

        def guard(nodes, key, **options):
            terms, edges = original(nodes, key, **options)
            for edge in edges:
                edge["guard"] = z3.BoolVal(False)
            return terms, edges

        for wrong, expected in (
            (value, f"model.{DOWN}@5.value"),
            (guard, f"model.{DOWN}@2.edge0"),
        ):
            # Issue the receipt first, so only the comparison sees the change.
            with (
                self.subTest(expected=expected),
                self.tools("down-step"),
                patch.object(induct.induction_terms, "lower", wrong),
            ):
                (record,) = induct.execute(
                    self.checker, self.scratch, induct.BY_NAME["down-step"]
                )
                self.assertEqual(record["status"], "disagreement")
                self.assertIn(expected, record["differences"])

    def test_outer_failure_frames_are_counted_as_uncompared(self):
        (record,) = self.execute("down-requires")
        self.assertEqual(
            record["steps"], dict(differences=[], compared=2, outer_failures=2)
        )


class Stalled(Fixture):
    def test_rejected_descent_is_no_counterexample(self):
        # A backend build of this loop would not terminate by itself.
        self.checker.hosts = dict(native=FILE)
        with patch.object(induct.backends, "execute", side_effect=AssertionError):
            (record,) = self.execute("down-limit")
        self.assertEqual(record["status"], "bounded", record["differences"])
        self.assertEqual(record["receipt"]["status"], "incomplete")
        self.assertFalse(any("replay" in r for r in record["receipt"]["functions"]))
        self.assertIsNone(record["expected"])
        self.assertIn("rank rejected", {e["reason"] for e in record["edges"]})

    def test_claimed_counterexample_is_found(self):
        def claim(receipt):
            receipt["functions"][0]["replay"] = {}

        (record,) = self.execute("down-limit", receipt=claim)
        self.assertEqual(record["differences"], ["proof.replay"])

    def test_limit_cannot_satisfy_a_returning_row(self):
        row = replace(induct.BY_NAME["down-limit"], expected=0)
        (record,) = self.execute("down-limit", row=row)
        self.assertEqual(record["differences"], ["evaluator.limit"])


class Receipts(Fixture):
    def test_every_binding_is_checked(self):
        row = induct.BY_NAME["down-step"]
        _, source, receipt = self.receipt(row.name)
        pins = {k: receipt["input"][k] for k in ("graph", "revision", "compiler")}
        induct.bind(row, receipt, source, **pins)
        changes = [dict(receipt, engine="variant_induction")]
        changes += [dict(receipt, schema="other"), dict(receipt, input=None)]
        changes += [dict(receipt, runtime_limits_proved=True), None]
        changes += [
            dict(receipt, input=dict(receipt["input"], **{key: "other"}))
            for key in ("source", *pins)
        ]
        for changed in changes:
            with (
                self.subTest(changed=changed),
                self.assertRaisesRegex(ValueError, "mismatched receipt"),
            ):
                induct.bind(row, changed, source, **pins)

    def test_mismatched_receipt_stops_execution(self):
        for key in ("source", "graph", "revision", "compiler"):

            def other(receipt, key=key):
                receipt["input"][key] = "other"

            with (
                self.subTest(key=key),
                self.assertRaisesRegex(ValueError, "mismatched receipt"),
            ):
                self.execute("down-step", receipt=other)

    def test_receipt_must_cover_every_call_edge(self):
        nodes, _, receipt = self.receipt("down-step")
        edges = [
            (e["function"], e["target"], e["recursive"])
            for e in induct.modeled(nodes, receipt)
        ]
        self.assertCountEqual(edges, [(DOWN, DOWN, True), (MAIN, DOWN, False)])

        def removed(rows):
            del rows[DOWN]["obligations"][
                [o["phase"] for o in rows[DOWN]["obligations"]].index("decrease")
            ]

        def retargeted(rows):
            for o in rows[MAIN]["obligations"]:
                if o["phase"] == "dependency":
                    o["target"] = MAIN

        def component(rows):
            rows[DOWN]["component"] = [DOWN, MAIN]

        def renamed(rows):
            rows[MAIN]["id"] = "app.other"

        for change, message in (
            (removed, "receipt call edge coverage"),
            (retargeted, "receipt call edge coverage"),
            (component, "receipt component drift"),
            (renamed, "receipt function coverage"),
        ):
            changed = deepcopy(receipt)
            change({r["id"]: r for r in changed["functions"]})
            with (
                self.subTest(change=change.__name__),
                self.assertRaisesRegex(ValueError, message),
            ):
                induct.modeled(nodes, changed)

    def test_refutation_must_replay_this_failure(self):
        def verdict(receipt):
            receipt["status"] = "proved"

        def missing(receipt):
            for row in receipt["functions"]:
                row.pop("replay", None)

        def frame(receipt):
            for row in receipt["functions"]:
                if row["id"] == MAIN:
                    row["replay"]["failure"]["stack"].pop()

        for change, expected in (
            (verdict, ["proof.status"]),
            (missing, ["proof.replay"]),
            (frame, ["proof.replay"]),
        ):
            with self.subTest(change=change.__name__):
                self.assertEqual(
                    self.differences("down-requires", receipt=change), expected
                )

    def test_verifier_response_is_checked(self):
        row = induct.BY_NAME["down-step"]
        _, source, receipt = self.receipt(row.name)
        wire = induct.review.encode(receipt)

        def prove(code, out=wire, err=b"", prior=None):
            done = SimpleNamespace(returncode=code, stdout=out, stderr=err)
            with patch.object(subprocess, "run", return_value=done):
                return induct.prove(FILE, self.scratch, row, source, prior)

        self.assertEqual(prove(0, prior=wire), (wire, receipt))
        with self.assertRaisesRegex(ValueError, "stale receipt"):
            prove(0, prior=wire + b"\n")
        with self.assertRaisesRegex(ValueError, "unexpected verifier exit"):
            prove(3)
        with self.assertRaisesRegex(ValueError, "unexpected verifier exit"):
            prove(0, err=b"warning")
        with self.assertRaisesRegex(induct.Refused, "unsupported graph"):
            prove(2, b"", b"unsupported graph")

    def test_mismatch_control_requires_the_stale_diagnostic(self):
        row = induct.BY_NAME["down-step"]
        _, source, receipt = self.receipt(row.name)
        for effect, refused in (
            (induct.Refused("stale receipt"), True),
            (induct.Refused("compiler drift"), False),
            (subprocess.TimeoutExpired("verifier", 60), False),
            ([(b"", receipt)], False),
        ):
            with (
                self.subTest(effect=effect),
                patch.object(induct, "prove", side_effect=effect) as prove,
            ):
                self.assertIs(
                    induct.refuses(FILE, self.scratch, row, source, receipt), refused
                )
                sent = induct.review.decode(prove.call_args.args[-1])
                self.assertNotEqual(sent["input"]["source"], receipt["input"]["source"])


class Refusals(Fixture):
    """Classify the verifier's exit 2 through its real response parser."""

    @contextmanager
    def refuse(self, reason):
        production = induct.prove
        stderr = f"Contract verification refused. {reason}\n".encode()
        done = SimpleNamespace(returncode=2, stdout=b"", stderr=stderr)
        with (
            self.tools("down-step"),
            patch.object(induct, "prove", production),
            patch.object(subprocess, "run", return_value=done),
        ):
            yield

    def test_admission_refusals_are_unsupported(self):
        for reason in sorted(induct.ADMISSION):
            with self.subTest(reason=reason), self.refuse(reason):
                report = induct.run(self.checker, self.scratch, ["down-step"])
                self.assertEqual(report["status"], "incomplete")
                self.assertEqual(report["totals"]["unsupported"], 1)
                self.assertIn(reason, report["rows"][0]["detail"])
                # A module with a recorded receipt was admitted before.
                with self.assertRaisesRegex(induct.Unadmitted, reason):
                    induct.execute(
                        self.checker,
                        self.scratch,
                        induct.BY_NAME["down-step"],
                        prior=b"{}",
                    )

    def test_admission_messages_are_current(self):
        text = "".join(
            (FILE.parent / name).read_text("utf-8")
            for name in ("induction.py", "verify_contracts.py")
        )
        for reason in induct.ADMISSION:
            with self.subTest(reason=reason):
                self.assertIn(f'"{reason}"', text)

    def test_child_timeouts_are_timeouts(self):
        # The quoted command alone exceeds the retained diagnostic length.
        command = [Path("/" + "long/" * 100 + "semaprax"), "graph", "snapshot.spx"]
        for seconds in (60, 0.5):
            error = subprocess.TimeoutExpired(command, seconds)
            with self.subTest(seconds=seconds), self.refuse(error):
                report = induct.run(self.checker, self.scratch, ["down-step"])
                self.assertEqual(report["status"], "incomplete")
                self.assertEqual(report["totals"]["timeout"], 1)
                self.assertEqual(report["rows"][0]["detail"], "verifier")

    def test_possible_disagreements_stop_the_run(self):
        for reason in (
            "interpreter outcome mismatch",
            "trace refused or changed",
            "trace binding drift",
            "compiler changed",
            "wrapper changed original functions",
            "graph refused input; run semaprax check for diagnostics",
            "expected module graph",
            "tool drift",
            "callable count changed",
            "",
        ):
            with (
                self.subTest(reason=reason),
                self.refuse(reason),
                self.assertRaisesRegex(induct.Refused, reason) as caught,
            ):
                induct.run(self.checker, self.scratch, ["down-step"])
            self.assertNotIsInstance(caught.exception, induct.Unadmitted)

    def test_other_output_is_never_an_admission_refusal(self):
        for stderr in (b"callable count\n", b"usage: verify_contracts.py\n", b""):
            with self.subTest(stderr=stderr):
                self.assertIs(type(induct.refusal(stderr)), induct.Refused)


class VariantLimits(Fixture):
    def evaluate(self, body):
        nodes = {MAIN: function(MAIN, [], [], body)}
        return induct.evaluate(nodes, SimpleNamespace(types={}))

    def total(self, depth):
        """Build a balanced sum that evaluates 2 ** (depth + 1) - 1 nodes."""
        body = number(0)
        for _ in range(depth):
            body = binary("+", body, body, "i64")
        return body

    def test_exhausted_steps_are_a_limit(self):
        result, frames = self.evaluate(self.total(13))
        self.assertIsNone(result)
        self.assertEqual([f["returned"] for f in frames], [False])
        result, frames = self.evaluate(self.total(4))
        self.assertEqual(result["outcome"], dict(kind="returned", value=0))
        self.assertEqual([f["returned"] for f in frames], [True])

    def test_other_evaluator_errors_are_raised(self):
        with self.assertRaisesRegex(ValueError, "unsupported expression"):
            self.evaluate(expression("other"))

    def test_reported_step_bound_is_current(self):
        worker = induct.VariantRecorder({}, {})
        for _ in range(induct.VARIANT_STEPS):
            worker.tick()
        with self.assertRaises(ValueError) as caught:
            worker.tick()
        self.assertEqual(str(caught.exception), induct.STEP_LIMIT)


class ToolPins(Fixture):
    def report(self, change=unchanged, names=("down-step", "grid-step")):
        """Join receipts whose inventories differ as the verifier's do."""

        def execute(_checker, _scratch, row, _prior=None):
            review = {"verify_contracts.py": "shared"}
            limits = dict(timeout_ms=1000)
            if row.profile == "variant":
                review["induct_variants.py"] = "variant"
                limits["symbolic_slots"] = 64
            receipt = dict(
                tools=dict(review=review, solver=dict(version="1")), limits=limits
            )
            change(row.name, receipt)
            return [
                dict(
                    name=row.name,
                    profile=row.profile,
                    target="interpreter",
                    status="agreed",
                    receipt=receipt,
                )
            ]

        with (
            patch.object(induct, "execute", execute),
            patch.object(induct, "refuses", return_value=True),
        ):
            return induct.run(self.checker, self.scratch, list(names))

    def test_profiles_keep_their_own_tools_and_limits(self):
        for names in (("down-step", "grid-step"), ("grid-step", "down-step")):
            with self.subTest(names=names):
                report = self.report(names=names)
                self.assertEqual(report["status"], "selection_agreed")
                tools = report["tools"]["verifier"]
                self.assertEqual(tools.keys(), {"scalar", "variant"})
                self.assertNotIn("induct_variants.py", tools["scalar"]["review"])
                self.assertIn("induct_variants.py", tools["variant"]["review"])
                self.assertEqual(
                    report["solver_limits"],
                    dict(
                        scalar=dict(timeout_ms=1000),
                        variant=dict(timeout_ms=1000, symbolic_slots=64),
                    ),
                )

    def test_changed_digests_and_limits_are_refused(self):
        def shared(name, receipt):
            if name == "grid-step":
                receipt["tools"]["review"]["verify_contracts.py"] = "changed"

        def nested(name, receipt):
            if name == "grid-step":
                receipt["tools"]["solver"]["version"] = "2"

        def own(name, receipt):
            if name == "grid-empty":
                receipt["tools"]["review"]["induct_variants.py"] = "changed"

        def missing(name, receipt):
            if name == "grid-empty":
                del receipt["tools"]["review"]["induct_variants.py"]

        def limit(name, receipt):
            if name == "grid-empty":
                receipt["limits"]["symbolic_slots"] = 32

        mixed, variants = ("down-step", "grid-step"), ("grid-step", "grid-empty")
        for change, names, message in (
            (shared, mixed, "verifier tool drift"),
            (nested, mixed, "verifier tool drift"),
            (own, variants, "verifier tool drift"),
            (missing, variants, "verifier tool drift"),
            (limit, variants, "verifier limit drift"),
        ):
            with (
                self.subTest(change=change.__name__),
                self.assertRaisesRegex(ValueError, message),
            ):
                self.report(change, names)

    def test_runner_files_are_pinned_before_and_after(self):
        pins = self.report()["tools"]["runner"]
        self.assertEqual(
            pins,
            {
                name: induct.regression.file_digest(FILE.parent / name)
                for name in (
                    "exercise_variants.py",
                    "operation_backends.py",
                    "operation_coverage.py",
                    "operation_induction.py",
                )
            },
        )
        for name in pins:
            with (
                self.subTest(name=name),
                patch.object(
                    induct, "runner_ids", side_effect=[pins, {**pins, name: "changed"}]
                ),
                self.assertRaisesRegex(ValueError, "^tool drift$"),
            ):
                self.report()


class Reports(Fixture):
    def report(self, name="down-step", **hooks):
        with self.tools(name, **hooks):
            return induct.run(self.checker, self.scratch, [name])

    def test_status_requires_agreement_and_receipt_refusal(self):
        report = self.report()
        self.assertEqual(report["status"], "selection_agreed")
        self.assertTrue(report["mismatched_receipt_refused"])
        self.assertIs(report["runtime_limits_proved"], False)
        with patch.object(induct, "refuses", return_value=False):
            self.assertEqual(self.report()["status"], "incomplete")
        wrong = self.report(trace=lambda outcome, _: outcome.update(value=1))
        self.assertEqual(wrong["status"], "disagreement")

    def test_unknown_selection_is_refused(self):
        with self.assertRaisesRegex(ValueError, "unknown induction case"):
            induct.run(self.checker, self.scratch, ["down-step", "missing"])

    def test_base_case_alone_leaves_an_edge_unreached(self):
        base, step = self.execute("down-base"), self.execute("down-step")
        edge = f"unreached edge scalar:down:{DOWN}:0->{DOWN}"
        self.assertEqual(induct.coverage_gaps(base), [edge])
        self.assertEqual(induct.coverage_gaps([*base, *step]), [])
        # A disagreement is no coverage, even though the edge was entered.
        wrong = [dict(r, status="disagreement") for r in step]
        self.assertEqual(induct.coverage_gaps([*base, *wrong]), [edge])

    def test_replay_regenerates_the_exact_report(self):
        report = self.report()
        with self.tools("down-step"):
            self.assertEqual(
                induct.replay(
                    self.checker, self.scratch, induct.review.encode(report)
                ),
                report,
            )

        def source(r):
            r["rows"][0]["source"] = "sha256:" + "0" * 64

        def program(r):
            r["rows"][0]["program"] += "\n"

        def receipt(r):
            r["rows"][0]["receipt"]["input"]["source"] = "sha256:" + "0" * 64

        def compiler(r):
            r["rows"][0]["receipt"]["input"]["compiler"] = "sha256:" + "0" * 64

        def proof(r):
            r["rows"][0]["receipt"]["functions"][0]["status"] = "incomplete"

        def total(r):
            r["totals"]["agreed"] += 1

        def targets(r):
            r["targets"].append("native")

        for change, message in (
            (source, "recorded source drift"),
            (program, "recorded source drift"),
            (receipt, "mismatched receipt"),
            (compiler, "mismatched receipt"),
            (proof, "stale receipt"),
            (total, "stale induction report"),
            (targets, "same targets"),
        ):
            changed = deepcopy(report)
            change(changed)
            with (
                self.subTest(change=change.__name__),
                self.tools("down-step"),
                self.assertRaisesRegex(ValueError, message),
            ):
                induct.replay(
                    self.checker, self.scratch, induct.review.encode(changed)
                )


if __name__ == "__main__":
    unittest.main()
