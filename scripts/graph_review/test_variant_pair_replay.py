"""Independent concrete checks for two proposed variant results."""

import copy
import importlib.util
import unittest

if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import variant_calls
import variant_unique_replay
from test_call_eval import binary, boolean, expr, integer


def setup():
    profile = variant_calls.Profile(
        {
            "choice": (
                "choice.type",
                {"choice.none": {}, "choice.some": {"choice.value": "i64"}},
            )
        },
        {},
        allow_bitwise=True,
    )
    node = {
        "kind": "function",
        "effects": [],
        "params": [{"id": "x", "type_id": "i64", "ownership_mode": "value"}],
        "return_type_id": "choice",
        "result_id": "r",
        "result": {"id": "r", "type_id": "choice", "ownership_mode": "value"},
        "requires_graph": [],
        "ensures_graph": [boolean(True, "post")],
        "body": {"kind": "not-executable"},
    }
    return profile, {"root": node}


def some(value):
    return {
        "variant": "choice.type",
        "case": "choice.some",
        "fields": {"choice.value": value},
    }


def word(name, *args):
    return expr("call", "i64", id="word", callee="core.num." + name, args=list(args))


class VariantPairReplay(unittest.TestCase):
    def test_pair_accepts_distinct_signed_payloads_without_body(self):
        profile, nodes = setup()
        x = expr("place", "i64", place={"root": "x", "projections": []})
        nodes["root"]["ensures_graph"] = [
            binary(
                ">=",
                word("i64_bit_and", x, integer(255)),
                integer(0),
                "bool",
                id="post",
            )
        ]
        variant_unique_replay.replay_pair(
            profile,
            nodes,
            "root",
            ["-1"],
            [some("-9223372036854775808"), some("9223372036854775807")],
        )

    def test_pair_rejects_malformed_identical_unsafe_and_hidden_calls(self):
        profile, original = setup()
        one, two = some("-1"), some("2")
        for args, answers in (
            ([], [one, two]),
            (["0"], [one]),
            (["0"], [one, one]),
            (["01"], [one, two]),
            (["0"], [one, some("+2")]),
        ):
            with (
                self.subTest(args=args, answers=answers),
                self.assertRaises(ValueError),
            ):
                variant_unique_replay.replay_pair(
                    profile, original, "root", args, answers
                )
        for clause in (
            boolean(False, "post"),
            binary(
                "==",
                word("i64_shl", integer(1), integer(64)),
                integer(0),
                "bool",
                id="post",
            ),
            binary(
                "||",
                boolean(True),
                binary(
                    "==",
                    word(
                        "i64_bit_and",
                        expr("call", "i64", id="bad", callee="helper", args=[]),
                        integer(1),
                    ),
                    integer(0),
                    "bool",
                ),
                "bool",
                id="post",
            ),
        ):
            nodes = copy.deepcopy(original)
            nodes["root"]["ensures_graph"] = [clause]
            with self.subTest(clause=clause), self.assertRaises(ValueError):
                variant_unique_replay.replay_pair(
                    profile, nodes, "root", ["0"], [one, two]
                )
