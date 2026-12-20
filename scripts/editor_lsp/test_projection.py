import copy
import importlib.util
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).parent))
_spec = importlib.util.spec_from_file_location(
    "editor_projection", Path(__file__).with_name("projection.py")
)
projection = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(projection)


class ProjectionTests(unittest.TestCase):
    def setUp(self):
        self.uri = "file:///project/main.spx"
        self.source = "A😀\r\nend".encode()
        self.rows = [
            {
                "severity": "error",
                "code": "E001",
                "message": "bad 😀",
                "location": {"start": 1, "end": 5},
                "help": "try again",
            },
            {
                "severity": "warning",
                "code": "W001",
                "message": "warning",
                "location": None,
                "help": None,
            },
        ]

    def test_roundtrip_parity_for_both_encodings(self):
        expected = [
            1,
            ["error", "E001", [1, 5], "bad 😀"],
            ["warning", "W001", None, "warning"],
        ]
        for encoding, end in [("utf-16", 3), ("utf-8", 5)]:
            publication = projection.publish(
                self.uri, 7, self.source, self.rows, encoding
            )
            diag = publication["params"]["diagnostics"][0]
            self.assertEqual(
                diag["range"],
                {
                    "start": {"line": 0, "character": 1},
                    "end": {"line": 0, "character": end},
                },
            )
            self.assertEqual(
                json.loads(
                    projection.brief(publication, self.uri, 7, self.source, encoding)
                ),
                expected,
            )
            self.assertEqual(diag["data"]["help"], "try again")
        empty = projection.publish(self.uri, 7, self.source, [], "utf-16")
        self.assertEqual(projection.brief(empty, self.uri, 7, self.source), b"[0]\n")

    def test_hostile_mutations_rejected(self):
        original = projection.publish(self.uri, 7, self.source, self.rows, "utf-16")
        mutations = [
            lambda m: m["params"].__setitem__("uri", "file:///other.spx"),
            lambda m: m["params"].__setitem__("version", True),
            lambda m: m["params"].__setitem__("version", 8),
            lambda m: m.__setitem__("id", 1),
            lambda m: m.__setitem__("method", "other"),
            lambda m: m["params"]["diagnostics"][0]["data"].__setitem__(
                "source", "sha256:" + "0" * 64
            ),
            lambda m: m["params"]["diagnostics"][0]["data"].__setitem__("version", 8),
            lambda m: m["params"]["diagnostics"][0]["data"].__setitem__("span", [1, 4]),
            lambda m: m["params"]["diagnostics"][0]["data"].__setitem__("span", [5, 1]),
            lambda m: m["params"]["diagnostics"][0]["data"].__setitem__(
                "span", [True, 5]
            ),
            lambda m: m["params"]["diagnostics"][0]["data"].__setitem__("help", 1),
            lambda m: m["params"]["diagnostics"][0].__setitem__("severity", True),
            lambda m: m["params"]["diagnostics"][0].__setitem__("severity", 3),
            lambda m: m["params"]["diagnostics"][0].__setitem__("code", ""),
            lambda m: m["params"]["diagnostics"][0].__setitem__("code", 1),
            lambda m: m["params"]["diagnostics"][0].__setitem__("message", None),
            lambda m: m["params"]["diagnostics"][0].__setitem__("source", "other"),
            lambda m: m["params"]["diagnostics"][0]["range"]["start"].__setitem__(
                "character", 2
            ),
            lambda m: m["params"]["diagnostics"][0]["range"]["end"].__setitem__(
                "line", 1
            ),
            lambda m: m["params"]["diagnostics"][1]["data"].__setitem__("span", [0, 1]),
        ]
        for number, mutate in enumerate(mutations):
            message = copy.deepcopy(original)
            mutate(message)
            with self.subTest(case=number), self.assertRaises(ValueError):
                projection.brief(message, self.uri, 7, self.source)
        with self.assertRaises(ValueError):
            projection.brief(original, self.uri, 7, self.source + b"x")
        with self.assertRaises(ValueError):
            projection.brief(original, self.uri, 8, self.source)


if __name__ == "__main__":
    unittest.main()
