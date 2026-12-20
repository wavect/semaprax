import copy
import unittest
from unittest.mock import patch

import compare


class ComparisonControls(unittest.TestCase):
    def test_contract_and_entry_identity(self):
        base = b'module a;\n@id("f")\nfn f() -> i64\n    ensures result == 1\n{\n    1\n}\n\n@id("app.main")\nfn main() -> i64\n{\n    f()\n}\n'
        changed_body = base.replace(b"    1\n}", b"    2\n}")
        self.assertEqual(
            compare.declaration_parts(base), compare.declaration_parts(changed_body)
        )
        self.assertNotEqual(
            compare.declaration_parts(base),
            compare.declaration_parts(base.replace(b"result == 1", b"result == 2")),
        )
        self.assertNotEqual(
            compare.declaration_parts(base),
            compare.declaration_parts(base.replace(b"    f()\n}", b"    0\n}")),
        )
        with self.assertRaises(ValueError):
            compare.declaration_parts(base + b'@id("app.main")\n')

    def test_nested_control_is_exactly_reconstructed(self):
        base = (compare.vectors.HERE / "v019.spx").read_bytes()
        self.assertEqual(
            compare.nested_source(base),
            (compare.HERE / "v019-nested.spx.refused").read_bytes(),
        )
        with self.assertRaises(ValueError):
            compare.nested_source(
                base.replace(b"sorted_values = vec_set", b"other = vec_set")
            )

    def test_prior_element_hash_and_observation_mutations_refuse(self):
        fixture = b'fixture\n@id("app.main")\n'
        cases = [([2, 1],)]
        args = cases[0]
        expected = [2, 1, 2]
        program = []
        for n, value in enumerate(expected):
            index = None if n == 0 else n - 1
            source = compare.vectors.source_for(
                fixture, compare.vectors.main_source("v019", args, index)
            )
            program.append(
                {
                    "source_sha256": compare.sha(source),
                    "stdout_sha256": compare.sha(compare.encode([value])),
                    "binary_sha256": compare.sha(b"binary"),
                    "build_status": 0,
                    "run_status": 0,
                }
            )
        pair = {
            "case": "v019",
            "fixture_sha256": compare.sha(fixture),
            "vectors": [
                {
                    "input": list(args),
                    "expected": expected,
                    "semaprax": expected,
                    "kodo": expected,
                    "outcome": "equal",
                    "programs": program,
                }
            ],
        }
        matched = [
            {
                "task": "v019",
                "index": 0,
                "observation": "length",
                "semaprax": {"cost": 1},
                "kodo": {"cost": 1},
                "kodo_stdout": compare.sha(compare.encode(expected[:1])),
                "kodo_binary": compare.sha(b"binary"),
            }
        ]
        with (
            patch.object(compare, "cost", return_value={"cost": 1}),
            patch.object(compare, "single_source", return_value=b"ko"),
        ):
            compare.check_prior("v019", fixture, cases, pair, matched, b"ko", None)
            for change in (
                "source_sha256",
                "stdout_sha256",
                "binary_sha256",
                "run_status",
            ):
                bad = copy.deepcopy(pair)
                bad["vectors"][0]["programs"][1][change] = "bad"
                with self.assertRaises(ValueError):
                    compare.check_prior(
                        "v019", fixture, cases, bad, matched, b"ko", None
                    )
            bad = copy.deepcopy(pair)
            bad["vectors"][0]["semaprax"][1] = True
            with self.assertRaises(ValueError):
                compare.check_prior("v019", fixture, cases, bad, matched, b"ko", None)
            bad = copy.deepcopy(matched)
            bad[0]["index"] = 1
            with self.assertRaises(ValueError):
                compare.check_prior("v019", fixture, cases, pair, bad, b"ko", None)


class RematchControls(unittest.TestCase):
    def test_matched_sequence_requires_every_bound_observation(self):
        import rematch

        report = compare.decode((compare.HERE / "local.json").read_bytes())["tasks"][0]
        task = report["case"]
        cases = [*compare.vectors.TASKS[task][1], *compare.EXTRA[task]]
        source = (compare.HERE / (task + ".spx")).read_bytes()

        def check(value):
            return rematch.check_sequence(task, cases, value, source)

        self.assertEqual(
            check(report), [n for args in cases for n in rematch.oracle(task, args)]
        )
        for field, value in [
            ("run_status", False),
            ("stdout_sha256", "invalid"),
            ("source_sha256", "invalid"),
        ]:
            changed = copy.deepcopy(report)
            changed["observations"][0]["programs"][0]["native"][field] = value
            with self.assertRaises(ValueError):
                check(changed)
        truncated = copy.deepcopy(report)
        truncated["observations"][-1]["programs"].pop()
        with self.assertRaises(ValueError):
            check(truncated)


if __name__ == "__main__":
    unittest.main()
