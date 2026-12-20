"""Controls for source-bound contract observations and refusal handling."""

import copy
import importlib.util
import json
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "vera_trial", Path(__file__).with_name("measure.py")
)
v = importlib.util.module_from_spec(spec)
spec.loader.exec_module(v)


def wire(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode()


def reports(case):
    status = "breaking" if case in ("relaxed_post", "narrowed_pre") else "compatible"
    witnesses = {}
    if case == "relaxed_post":
        witnesses["added_result"] = {"args": [1], "result": 0}
    if case == "narrowed_pre":
        witnesses["removed_input"] = {"args": [1]}
    full = wire(
        {
            "status": status,
            "rows": [
                {
                    "id": "probe.score",
                    "status": status,
                    "comparison": {"status": status, "witnesses": witnesses},
                }
            ],
        }
    )
    compact = wire(
        {
            "status": status,
            "receipt": v.k.sha256(full),
            "rows": [
                [
                    "probe.score",
                    "matched",
                    status,
                    [],
                    [],
                    None,
                    [],
                    [],
                    [status, None, witnesses],
                    None,
                    None,
                ]
            ],
        }
    )
    return full, compact, 3 if status == "breaking" else 0


class Controls(unittest.TestCase):
    def test_matched_contract_cases_and_stable_ids(self):
        for language in ("vera", "semaprax"):
            states = v.fixtures(language)
            self.assertEqual(set(states), set(v.CASES))
            self.assertEqual(len(set(states.values())), 4)
            if language == "semaprax":
                self.assertTrue(
                    all(
                        b'@id("probe.score")' in value
                        and b'@id("app.main")' in value
                        and b"ensures result == 0" in value
                        for value in states.values()
                    )
                )
                self.assertIn(b"ensures result == x", states["wrong_body"])
                self.assertIn(b"ensures true", states["relaxed_post"])
                self.assertIn(b"requires x == 0", states["narrowed_pre"])
            else:
                self.assertIn(b"ensures(@Int.result == @Int.0)", states["wrong_body"])
                self.assertIn(b"ensures(true)", states["relaxed_post"])
                self.assertIn(b"requires(@Int.0 == 0)", states["narrowed_pre"])

    def test_contract_comparison_witnesses_and_receipt(self):
        for case in v.CASES:
            full, compact, status = reports(case)
            observation = v.compare_report(full, compact, status, status, case)
            self.assertEqual(observation["scope"], "contracts_only")
            self.assertEqual(
                observation["status"], "breaking" if status == 3 else "compatible"
            )
            broken = json.loads(compact)
            broken["receipt"] = "sha256:stale"
            with self.assertRaises(ValueError):
                v.compare_report(full, wire(broken), status, status, case)
            with self.assertRaises(ValueError):
                v.compare_report(full, compact, 1, status, case)
        full, compact, status = reports("relaxed_post")
        mutated = json.loads(full)
        mutated["rows"][0]["comparison"]["witnesses"]["added_result"]["result"] = 1
        wrong = wire(mutated)
        compact = wire(
            {
                "status": "breaking",
                "receipt": v.k.sha256(wrong),
                "rows": [
                    [
                        "probe.score",
                        "matched",
                        "breaking",
                        [],
                        [],
                        None,
                        [],
                        [],
                        [
                            "breaking",
                            None,
                            mutated["rows"][0]["comparison"]["witnesses"],
                        ],
                        None,
                        None,
                    ]
                ],
            }
        )
        with self.assertRaises(ValueError):
            v.compare_report(wrong, compact, status, status, "relaxed_post")

    def test_verifier_status_and_against_refusal(self):
        verification = dict(
            tier1_verified=1, tier3_runtime=0, total=1, assumptions=0, timeout_ms=1000
        )
        raw = wire(
            dict(
                ok=True,
                diagnostics=[],
                warnings=[],
                verification=verification,
                obligations=[dict(kind="postcondition", status="verified")],
            )
        )
        observation = v.semantic_verify(raw, 0)
        self.assertTrue(observation["ok"])
        self.assertEqual(observation["obligations"][0]["status"], "verified")
        with self.assertRaises(ValueError):
            v.semantic_verify(raw, 1)
        malformed = copy.deepcopy(json.loads(raw))
        malformed.pop("verification")
        with self.assertRaises(ValueError):
            v.semantic_verify(wire(malformed), 0)
        refused = wire(
            dict(
                ok=False,
                diagnostics=[
                    dict(error_code="E901", description="--against is not an option")
                ],
            )
        )
        self.assertFalse(v.refusal(refused, 1)["supported"])
        with self.assertRaises(ValueError):
            v.refusal(refused, 0)
        with self.assertRaises(ValueError):
            v.decode(b'{"a":1,"a":2}')


if __name__ == "__main__":
    unittest.main()
