import json
from types import SimpleNamespace
import unittest

import boundaries


def result(status, stdout=b"", stderr=b""):
    return SimpleNamespace(status=status, stdout=stdout, stderr=stderr)


class BoundaryControls(unittest.TestCase):
    def test_sqrt_trace_matches_floor_and_reduces_work(self):
        for n in boundaries.ROOTS:
            old, before = boundaries.steps(n, True)
            new, after = boundaries.steps(n, False)
            self.assertEqual(old, new)
            self.assertLessEqual(after, before)
            self.assertLessEqual(new * new, n)
            self.assertGreater((new + 1) * (new + 1), n)
        self.assertEqual(boundaries.steps(1, True)[1], 10)
        self.assertEqual(boundaries.steps(1, False)[1], 0)
        for invalid in (-1, 2**63, True):
            with self.assertRaises(ValueError):
                boundaries.steps(invalid, False)

    def test_success_and_contract_controls_refuse_wrong_outcomes(self):
        validate = boundaries.validate_outcome
        validate("interpreter", result(0, b"42\n"), 42, "v001.abs_val")
        validate(
            "interpreter", result(1, stderr=boundaries.STATUS), None, "v001.abs_val"
        )
        validate(
            "native",
            result(
                70,
                stderr=b"SEMAPRAX contract failure\n  contract: requires n > 0 in v001.abs_val\n  arguments: n = -1\n",
            ),
            None,
            "v001.abs_val",
        )
        validate(
            "wasm",
            result(0, json.dumps({"status": "contract_fail", "code": 1}).encode()),
            None,
            "v001.abs_val",
        )
        validate(
            "wasm",
            result(0, json.dumps({"status": "returned", "values": ["42"]}).encode()),
            42,
            "v001.abs_val",
        )
        bad = [
            ("interpreter", result(0, b"41\n"), 42),
            ("interpreter", result(1, b"bad", boundaries.STATUS), None),
            (
                "native",
                result(
                    70,
                    stderr=b"SEMAPRAX contract failure\n  contract: requires n > 0 in other\n  arguments: n = -1\n",
                ),
                None,
            ),
            ("wasm", result(0, b'{"status":"contract_fail","code":true}'), None),
            ("wasm", result(0, b'{"status":"trap","code":1}'), None),
            ("wasm", result(0, b'{"status":"returned","values":["41"]}'), 42),
        ]
        for lane, observed, expected in bad:
            with self.subTest(lane=lane, observed=observed):
                with self.assertRaises(ValueError):
                    validate(lane, observed, expected, "v001.abs_val")


if __name__ == "__main__":
    unittest.main()
