"""Small independent controls for replay of the captured token experiment."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import law_trace


def control():
    common = dict(candidate_revision="revision", policy_digest="strict")
    laws = [dict(law_id=f"calculator.reach{i:03}", satisfied=i != 0) for i in range(100)]
    ordinary = [dict(common, laws=laws[i : i + 50]) for i in (0, 50)]
    ordinary.append(dict(common, law=laws[0]))
    delta = [
        dict(
            common,
            base="a",
            current="b",
            publication_authority=False,
            offset=0,
            next_offset=None,
            changes=[dict(law_id=laws[0]["law_id"], current=laws[0])],
        ),
        dict(common, current="b", law_id=laws[0]["law_id"], witness_values="redacted"),
    ]
    return dict(
        index=0,
        accepted=False,
        ordinary=list(map(json.dumps, ordinary)),
        delta=list(map(json.dumps, delta)),
    )


class TraceReplay(unittest.TestCase):
    def test_exact(self):
        law_trace.replay([control()])

    def test_missing_failure_stale_expansion_policy_drift_and_cursor(self):
        for index, key, value in [
            (0, "changes", []),
            (1, "current", "a"),
            (1, "policy_digest", "other"),
            (0, "next_offset", 1),
            (1, "witness_values", "visible"),
        ]:
            row = control()
            doc = json.loads(row["delta"][index])
            doc[key] = value
            row["delta"][index] = json.dumps(doc)
            with self.subTest(key=key), self.assertRaises(ValueError):
                law_trace.replay([row])
