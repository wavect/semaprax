import json
from copy import deepcopy
from types import SimpleNamespace
import unittest

from run import kodo_observation, source_digest, witness_observation

BROKEN_OUT = b"test identity ... FAILED\n\ntest result: FAILED. 0 passed; 1 failed; 0 skipped; 0 todo; 1 total\n"
VALID_OUT = b"test identity ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 skipped; 0 todo; 1 total\n"
ASSERT = b"assertion failed: assert_eq\n  left:  100\n  right: 101\n"
SOURCE = b"module sample;\n"


def result(status, stdout, stderr=b""):
    return SimpleNamespace(returncode=status, stdout=stdout, stderr=stderr)


def witness(broken):
    observation = (
        {
            "outcome": "counterexample",
            "probes": 63,
            "accepted": 59,
            "case_index": 8,
            "ensures_index": 0,
            "stop": "pass_complete",
            "original": {
                "arguments": [{"name": "x", "value": "9223372036854775807"}],
                "result": "9223372036854775806",
            },
            "reduced": {"arguments": [{"name": "x", "value": "101"}], "result": "100"},
        }
        if broken
        else {
            "outcome": "no_counterexample_observed",
            "cases": 16,
            "passed": 16,
            "filtered": 0,
            "runtime": 0,
            "ensures": 1,
        }
    )
    return {
        "schema": "semaprax.property-witness.v1",
        "authority": "none",
        "stable_id": "probe.identity",
        "seed": "42",
        "max_cases": 16,
        "max_probes": 256,
        "source_sha256": source_digest(SOURCE),
        "revision": "sha256:" + "a" * 64,
        "steps": 30,
        "observation": observation,
    }


def response(doc):
    return result(0, json.dumps(doc).encode() + b"\n")


class Observation(unittest.TestCase):
    def test_kodo_exit_zero_does_not_imply_property_passed(self):
        self.assertEqual(
            kodo_observation(result(0, BROKEN_OUT, ASSERT), True)["outcome"],
            "counterexample",
        )
        self.assertEqual(
            kodo_observation(result(0, VALID_OUT), False)["outcome"],
            "no_counterexample_observed",
        )
        for candidate, broken in [
            (result(0, b"", ASSERT), True),
            (result(1, BROKEN_OUT, ASSERT), True),
            (result(0, BROKEN_OUT, b"compiler error\n"), True),
            (result(0, BROKEN_OUT, ASSERT * 17), True),
            (result(0, VALID_OUT, ASSERT), False),
            (result(0, b""), False),
        ]:
            with self.subTest(candidate=candidate), self.assertRaises(ValueError):
                kodo_observation(candidate, broken)

    def test_witness_identity_and_wrong_results(self):
        for broken in (True, False):
            doc = witness(broken)
            self.assertEqual(witness_observation(response(doc), broken, SOURCE), doc)
            for key, value in [
                ("schema", "wrong"),
                ("authority", "yes"),
                ("stable_id", "other"),
                ("seed", "43"),
                ("max_cases", True),
                ("max_probes", 255),
                ("source_sha256", "wrong"),
                ("steps", 0),
            ]:
                changed = dict(doc, **{key: value})
                with self.subTest(key=key), self.assertRaises(ValueError):
                    witness_observation(response(changed), broken, SOURCE)
        for broken, key, bad in [
            (True, "ensures_index", False),
            (True, "original", {}),
            (False, "passed", 0),
            (False, "runtime", 1),
        ]:
            changed = deepcopy(witness(broken))
            changed["observation"][key] = bad
            with self.assertRaises(ValueError):
                witness_observation(response(changed), broken, SOURCE)
        changed = deepcopy(witness(True))
        changed["observation"]["reduced"]["result"] = "101"
        with self.assertRaises(ValueError):
            witness_observation(response(changed), True, SOURCE)
        with self.assertRaises(ValueError):
            witness_observation(result(0, b'{"schema":1,"schema":1}'), True, SOURCE)
        with self.assertRaises(ValueError):
            witness_observation(result(1, response(witness(True)).stdout), True, SOURCE)


if __name__ == "__main__":
    unittest.main()
