"""Cross-contract evidence, incomplete observations and CLI option identity."""

import contextlib
import io
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import boundary_delta as delta  # noqa: E402
import result_challenges as c  # noqa: E402


def outcome(value):
    return dict(
        kind="returned",
        evidence=dict(
            site=None, outcome=dict(kind="returned", type="i64", value=value)
        ),
    )


def rows():
    return [
        dict(
            change="same_return",
            arguments=[str(i)],
            before=outcome(str(i)),
            after=outcome(str(i)),
        )
        for i in range(4)
    ]


SIGNATURE = dict(result="i64", parameters=[["x", "i64"]])


class Challenges(unittest.TestCase):
    def test_only_verified_repairs_are_challenged(self):
        repaired = dict(
            change="repaired",
            arguments=["1"],
            before=dict(kind="ensures", evidence=dict(site=dict(function="f"))),
            after=outcome("1"),
        )
        unverified = dict(repaired, change="unverified_repair")

        def assess(nodes, fn, args, value):
            return dict(status="accepted" if nodes or value == "1" else "rejected")

        with patch.object(c.result_predicates, "assess", side_effect=assess):
            result = c.compare(
                [repaired, unverified], SIGNATURE, "f", {}, {"new": 1}, 4096
            )
        self.assertEqual(result["shared_calls"], 1)
        self.assertTrue(result["counts"]["new_permission"])
        self.assertEqual(c.decision("repaired", result), "weakened")
        self.assertTrue(all(trial["row"] == 0 for trial in result["trials"]))

    def test_signed_extrema_holes_and_booleans(self):
        low, high = str(-(1 << 63)), str((1 << 63) - 1)
        self.assertEqual(
            c.candidates(SIGNATURE, [low], low, low),
            [str(int(low) + 1), "0", "-1", "1", high],
        )
        self.assertEqual(
            c.candidates(SIGNATURE, ["9"], high, high),
            [str(int(high) - 1), "9", "0", "-1", "1", low],
        )
        self.assertEqual(
            c.candidates(SIGNATURE, ["2"], "1", "3")[:5], ["1", "3", "0", "2", "4"]
        )
        self.assertEqual(
            c.candidates({"result": "bool"}, [], "false", "false"), ["true"]
        )
        self.assertEqual(
            c.candidates({"result": "bool"}, [], "true", "false"), ["true", "false"]
        )

    def test_round_robin_and_coverage(self):
        with patch.object(
            c.result_predicates, "assess", return_value=dict(status="accepted")
        ):
            full = c.compare(rows(), SIGNATURE, "f", {}, {}, 4096)
            self.assertEqual(full["eligible"], 22)
            self.assertEqual(full["counts"]["shared_permission"], 22)
            self.assertEqual(c.decision("preserved", full), "preserved")
            self.assertEqual([t["row"] for t in full["trials"][:8]], [0, 1, 2, 3] * 2)
            for n in range(1, 22):
                cut = c.compare(rows(), SIGNATURE, "f", {}, {}, n)
                self.assertEqual(cut["trials"], full["trials"][:n])
                self.assertEqual(cut["skipped"], 22 - n)
                self.assertEqual(c.decision("preserved", cut), "incomplete")
        self.assertEqual(
            c.decision("repaired", c.compare([], SIGNATURE, "f", {}, {}, 1)),
            "incomplete",
        )
        for invalid in (0, -1, True, 4097):
            with self.assertRaises(ValueError):
                c.compare(rows(), SIGNATURE, "f", {}, {}, invalid)

    def test_inconclusive_never_counts_as_rejection(self):
        for other in ("accepted", "rejected", "inconclusive"):
            self.assertEqual(c.classify("inconclusive", other), "inconclusive")
            self.assertEqual(c.classify(other, "inconclusive"), "inconclusive")
        self.assertEqual(c.classify("accepted", "rejected"), "restricted")
        self.assertEqual(c.classify("rejected", "accepted"), "new_permission")
        unsupported = c.compare(rows(), SIGNATURE, "f", {}, {}, 4096)
        self.assertEqual(unsupported["counts"]["inconclusive"], 22)
        self.assertEqual(c.decision("preserved", unsupported), "incomplete")
        self.assertEqual(c.decision("masked_failure", unsupported), "masked_failure")
        status, check = c.repair({}, "f", ["1"], {"kind": "runtime"}, outcome("2"))
        self.assertEqual((status, check["phase"]), ("unverified_repair", "requires"))
        nested = dict(kind="ensures", evidence=dict(site=dict(function="g")))
        self.assertEqual(
            c.repair({}, "f", ["1"], nested, outcome("2"))[0], "unverified_repair"
        )

    def test_recursive_failure_checks_admission_for_the_outer_arguments(self):
        outer = [dict(name="x", type="i64", value="1")]
        inner = [dict(name="x", type="i64", value="0")]
        site = dict(function="f", arguments=inner)
        before = dict(kind="ensures", evidence=dict(arguments=outer, site=site))
        with (
            patch.object(c.result_predicates, "admit") as admit,
            patch.object(c.result_predicates, "assess") as assess,
        ):
            admit.return_value = dict(status="inconclusive", reason="nested_failure")
            assess.return_value = dict(status="accepted")
            status, check = c.repair({}, "f", ["1"], before, outcome("2"))
            self.assertEqual(
                (status, check["phase"]), ("unverified_repair", "requires")
            )
            admit.assert_called_once_with({}, "f", ["1"])
            assess.assert_not_called()

            # Recursion in the body can fail after the outer guards passed.
            admit.return_value = dict(status="accepted")
            status, check = c.repair({}, "f", ["1"], before, outcome("2"))
            self.assertEqual((status, check["phase"]), ("repaired", "ensures"))
            assess.assert_called_once_with({}, "f", ["1"], "2")

    def test_known_actual_cannot_be_rejected(self):
        data = rows()
        data[0].update(change="changed_result", after=outcome("5"))
        with patch.object(
            c.result_predicates, "assess", return_value=dict(status="rejected")
        ):
            with self.assertRaisesRegex(ValueError, "disagrees"):
                c.compare(data, SIGNATURE, "f", {}, {}, 4096)

    def test_whole_examples_and_exact_omissions(self):
        def assess(nodes, fn, args, value):
            if nodes or int(value) < int(args[0]):
                return dict(status="rejected", index=0, clause="clause.😀")
            return dict(status="accepted")

        with patch.object(c.result_predicates, "assess", side_effect=assess):
            detail = c.compare(rows(), SIGNATURE, "f", {"f": 1}, {}, 4096)
        report = dict(
            rows=rows(),
            function="f",
            counts={"same_return": 4},
            cases=4,
            before=dict(plan={}),
            after=dict(plan={}),
            decision=c.decision("preserved", detail),
            challenges=detail,
        )
        self.assertEqual(report["decision"], "weakened")
        encode = delta.review.encode
        wire = encode(report)
        view = json.loads(delta.brief(report, wire, 8192))
        self.assertEqual(len(view["examples"]), 8)
        self.assertEqual(view["examples"][0]["alternate"], dict(type="i64", value="1"))
        self.assertEqual(view["examples"][0]["before"]["clause"], "clause.😀")
        self.assertEqual(view["challenges"]["counts"]["both_reject"], 14)
        for n in range(9):
            expected = encode(dict(view, examples=view["examples"][:n], omitted=8 - n))
            self.assertEqual(delta.brief(report, wire, len(expected)), expected)
            if n:
                self.assertEqual(
                    json.loads(delta.brief(report, wire, len(expected) - 1))["omitted"],
                    9 - n,
                )
            else:
                with self.assertRaises(ValueError):
                    delta.brief(report, wire, len(expected) - 1)


class Options(unittest.TestCase):
    BASE = [
        "--before=/a",
        "--after=/b",
        "--compiler=/c",
        "--scratch=/d",
        "--function=f",
    ]

    def test_refused_before_any_compiler_work(self):
        bad = [
            ["--" + key + "=/other"]
            for key in ("before", "after", "compiler", "scratch", "function")
        ]
        bad.extend(
            [
                ["--verify=/v", "--verify", "/w"],
                ["--midpoints"] * 2,
                ["--strict"] * 2,
                ["--max-cases", "--strict"],
                ["--max-c", "2"],
                ["--max-cases", "257"],
                ["--challenge-results=4097"],
                ["--max-bytes=4194305"],
            ]
        )
        for option in ("--max-cases", "--challenge-results", "--max-bytes"):
            bad.append([option + "=1", option, "2"])
            bad.extend(
                [
                    [option + "=" + s]
                    for s in ("", "0", "01", "-1", "+1", "1_0", "１２", "1 ", "1\n")
                ]
            )
        for args in bad:
            with (
                self.subTest(args=args),
                patch.object(delta, "audit") as audit,
                contextlib.redirect_stderr(io.StringIO()),
            ):
                with self.assertRaises(SystemExit) as caught:
                    delta.main(self.BASE + args)
                self.assertEqual(caught.exception.code, 2)
                audit.assert_not_called()

    def test_exact_maxima_and_equals_forms(self):
        with (
            patch.object(delta, "audit", side_effect=ValueError("test")) as audit,
            contextlib.redirect_stderr(io.StringIO()),
        ):
            self.assertEqual(
                delta.main(
                    self.BASE
                    + [
                        "--challenge-results=4096",
                        "--max-cases=256",
                        "--max-bytes=4194304",
                        "--midpoints",
                    ]
                ),
                2,
            )
            self.assertEqual(audit.call_args.args[-4:], (256, True, 4096, 2))
