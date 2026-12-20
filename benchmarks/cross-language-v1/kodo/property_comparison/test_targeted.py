import json
from types import SimpleNamespace
import unittest

from targeted import parse_report, source_digest

SOURCE = b"module probe;\n"
RANGES = [{"parameter": "x", "min": "0", "max": "1000"}]


def document():
    return {
        "schema": "semaprax.property-witness-targeted.v1",
        "authority": "none",
        "source_sha256": source_digest(SOURCE),
        "revision": "sha256:" + "a" * 64,
        "stable_id": "probe.identity",
        "seed": "42",
        "max_cases": 16,
        "max_probes": 256,
        "mode": "range",
        "ranges": RANGES,
        "coupled": False,
        "attempted": 2,
        "total": None,
        "truncated": None,
        "steps": 100,
        "observation": {
            "outcome": "counterexample",
            "reduced": {"arguments": [{"name": "x", "value": "101"}], "result": "100"},
        },
    }


def run(doc, status=3):
    return SimpleNamespace(
        returncode=status, stderr=b"", stdout=(json.dumps(doc) + "\n").encode()
    )


def parse(result):
    return parse_report(
        result,
        SOURCE,
        "probe.identity",
        mode="range",
        ranges=RANGES,
        coupled=False,
        cases=16,
        seed=42,
        expected_exit=3,
    )


class Targeted(unittest.TestCase):
    def test_exact_identity(self):
        doc = document()
        self.assertEqual(parse(run(doc)), doc)
        for field, value in [
            ("authority", "yes"),
            ("stable_id", "wrong"),
            ("source_sha256", "bad"),
            ("mode", "product"),
            ("seed", "43"),
            ("ranges", []),
            ("coupled", True),
            ("max_cases", True),
            ("max_probes", 1),
            ("revision", "bad"),
        ]:
            with self.subTest(field=field), self.assertRaises(ValueError):
                parse(run(dict(doc, **{field: value})))

    def test_reject_status_error_and_duplicate_json(self):
        with self.assertRaises(ValueError):
            parse(run(document(), 0))
        with self.assertRaises(ValueError):
            parse(
                SimpleNamespace(
                    returncode=3, stdout=b'{"schema":1,"schema":1}\n', stderr=b""
                )
            )
        with self.assertRaises(ValueError):
            parse(
                SimpleNamespace(
                    returncode=3, stdout=run(document()).stdout, stderr=b"bad"
                )
            )


if __name__ == "__main__":
    unittest.main()
