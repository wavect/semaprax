"""Offline unit coverage for source and response binding helpers."""

import importlib.util
import json
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "fs_policy", Path(__file__).with_name("measure.py")
)
subject = importlib.util.module_from_spec(spec)
spec.loader.exec_module(subject)


class PolicyMeasureTests(unittest.TestCase):
    def test_cases_are_unique_and_source_bound(self):
        cases = list(subject.fixtures())
        self.assertEqual(
            [c["case"] for c in cases],
            ["pure", "read", "write", "unused", "disconnected", "hidden"],
        )
        self.assertEqual(len({subject.m.sha(c["semaprax"]) for c in cases}), len(cases))
        self.assertEqual(
            [c["status"] for c in cases],
            ["allowed", "allowed", "denied", "denied", "denied", "invalid"],
        )

    def test_deny_cannot_be_replaced_by_success_or_a_different_source(self):
        case = list(subject.fixtures())[3]
        sha = subject.m.sha(case["semaprax"])
        a = {"file": "probe.ail", "passed": True, "error_count": 0, "errors": []}
        b = {
            "schema": "semaprax.check-batch.v1",
            "items": [{"source": sha, "exit": 0, "rows": [{"status": "verified"}]}],
        }
        policy = {
            "schema": "semaprax.check-fs-readonly.v1",
            "source": sha,
            "status": "denied",
            "permits": ["fs.write"],
            "writers": [],
            "diagnostics": [],
        }

        def verify(p):
            subject.validate(
                case,
                0,
                json.dumps(a),
                b"",
                0,
                json.dumps(b),
                b"",
                1,
                json.dumps(p),
                b"",
            )

        verify(policy)
        for change in (
            dict(status="allowed"),
            dict(source=subject.m.sha(b"")),
            dict(permits=[]),
            dict(writers=["unknown"]),
            dict(diagnostics=[{}]),
        ):
            with self.assertRaises(ValueError):
                verify({**policy, **change})

    def test_json_rejects_duplicate_keys(self):
        with self.assertRaises((ValueError, AssertionError)):
            subject.decode(b'{"a": 1, "a": 2}')
        self.assertEqual(subject.decode(b'{\n"a": 1\n}'), {"a": 1})


if __name__ == "__main__":
    unittest.main()
