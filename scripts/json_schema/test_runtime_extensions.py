"""Live v5/v6 parity for extended diagnostic traversal and exact numbers."""

import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
TOOLS = ("ENGINE", "ENGINE_PIN", "SPX", "EMITTER", "CLANG")
SCHEMAS = [
    b'{"if":{"type":"integer"},"then":{"minimum":5},"else":{"type":"string"},"allOf":[{"not":{"type":"null"}}],"anyOf":[{"type":"integer"},{"type":"string"}],"oneOf":[{"type":"number"},{"type":"boolean"}],"not":{"type":"null"}}',
    b'{"type":"array","prefixItems":[{"type":"string"}],"items":{"type":"integer"},"contains":{"type":"integer"},"minContains":2,"maxContains":2}',
    b'{"type":"object","propertyNames":{"minLength":2},"dependentRequired":{"aa":["bb"]},"dependentSchemas":{"aa":{"required":["cc"]}}}',
    b'{"type":"number","maximum":9007199254740992,"multipleOf":0.00000001}',
]
# Expected tuples are (keyword, schema path, byte offset, instance path).
CASES = [
    (0, b"5", []),
    (0, b"1", [("minimum", "/then/minimum", 0, "")]),
    (
        0,
        b"null",
        [
            ("type", "/else/type", 0, ""),
            ("not", "/allOf/0/not", 0, ""),
            ("anyOf", "/anyOf", 0, ""),
            ("oneOf", "/oneOf", 0, ""),
            ("not", "/not", 0, ""),
        ],
    ),
    (0, b"false", [("type", "/else/type", 0, ""), ("anyOf", "/anyOf", 0, "")]),
    (1, b'["a",1,2]', []),
    (
        1,
        b'[true,"x",3]',
        [
            ("type", "/prefixItems/0/type", 1, "/0"),
            ("type", "/items/type", 6, "/1"),
            ("minContains", "/minContains", 0, ""),
        ],
    ),
    (1, b'["a",1,2,3]', [("maxContains", "/maxContains", 0, "")]),
    (2, b'{"aa":1,"bb":2,"cc":3}', []),
    (
        2,
        b'{"a":1,"aa":1}',
        [
            ("minLength", "/propertyNames/minLength", 1, "/a"),
            ("dependentRequired", "/dependentRequired/aa/0", 0, ""),
            ("required", "/dependentSchemas/aa/required/0", 0, ""),
        ],
    ),
    (3, b"9007199254740992", []),
    (3, b"9007199254740993", [("maximum", "/maximum", 0, "")]),
    (3, b"-2e-8", []),
    (3, b"1e-9", [("multipleOf", "/multipleOf", 0, "")]),
    (3, b"0.00000002", []),
]


def encoded(data):
    return base64.b64encode(data).decode("ascii")


def request():
    return json.dumps(
        {
            "schemas": [encoded(schema) for schema in SCHEMAS],
            "documents": [
                {"schema": index, "document": encoded(document)}
                for index, document, _ in CASES
            ],
        },
        separators=(",", ":"),
    ).encode()


@unittest.skipUnless(
    all(os.environ.get(name) for name in TOOLS),
    "set ENGINE, ENGINE_PIN, SPX, EMITTER and CLANG",
)
class RuntimeExtensions(unittest.TestCase):
    def test_expanded_v5_v6_parity(self):
        for name in ("ENGINE", "SPX", "EMITTER", "CLANG"):
            self.assertTrue(Path(os.environ[name]).is_absolute(), name)
        with tempfile.TemporaryDirectory(dir=HERE) as directory:
            scratch = Path(directory)
            common = [
                sys.executable,
                str(HERE / "validate_batch.py"),
                "--scratch",
                str(scratch),
            ]
            commands = [
                common
                + [
                    "--engine",
                    os.environ["ENGINE"],
                    "--engine-pin",
                    os.environ["ENGINE_PIN"],
                ],
                common
                + [
                    "--compiler",
                    os.environ["SPX"],
                    "--emitter",
                    os.environ["EMITTER"],
                    "--cc",
                    os.environ["CLANG"],
                ],
            ]
            outputs = []
            for command in commands:
                result = subprocess.run(
                    command,
                    input=request(),
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    cwd=HERE,
                    timeout=900,
                )
                self.assertEqual(
                    result.returncode, 0, result.stderr.decode(errors="replace")
                )
                outputs.append(result.stdout)
            self.assertEqual(outputs[0], outputs[1])
            reports = [json.loads(line) for line in outputs[0].splitlines()]
            self.assertEqual(len(reports), len(CASES))
            for (_, document, expected), report in zip(CASES, reports):
                with self.subTest(document=document):
                    self.assertFalse(report["truncated"])
                    self.assertEqual(
                        [
                            (
                                e["keyword"],
                                e["schemaPath"],
                                e["offset"],
                                e["instancePath"],
                            )
                            for e in report["errors"]
                        ],
                        expected,
                    )


if __name__ == "__main__":
    unittest.main()
