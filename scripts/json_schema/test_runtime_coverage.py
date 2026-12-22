"""Live v5/v6 parity for evaluated locations and patterns."""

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
    b'{"patternProperties":{"^a":{"type":"string"},"z$":{"pattern":"^ok"}},"unevaluatedProperties":{"type":"boolean"}}',
    b'{"properties":{"obj":{"properties":{"x":{"type":"integer"}},"unevaluatedProperties":{"type":"boolean"}}},"dependentSchemas":{"obj":{"properties":{"extra":{"type":"integer"}}}},"unevaluatedProperties":{"type":"boolean"}}',
    b'{"anyOf":[{"properties":{"a":{"type":"integer"}},"required":["a"]},{"properties":{"b":{"type":"string"}},"required":["b"]}],"unevaluatedProperties":{"type":"boolean"}}',
    b'{"prefixItems":[{"type":"integer"}],"contains":{"type":"string"},"unevaluatedItems":{"type":"boolean"}}',
]
CASES = [
    (0, b'{"az":"ok"}', []),
    (0, b'{"az":"bad"}', [("pattern", "/patternProperties/z$/pattern", 6, "/az")]),
    (0, b'{"a":"yes","z":"ok"}', []),
    (0, b'{"q":true}', []),
    (0, b'{"q":1}', [("type", "/unevaluatedProperties/type", 5, "/q")]),
    (1, b'{"obj":{"x":1},"extra":2}', []),
    (1, b'{"obj":{"x":1,"y":true}}', []),
    (
        1,
        b'{"obj":{"x":1,"y":2}}',
        [("type", "/properties/obj/unevaluatedProperties/type", 18, "/obj/y")],
    ),
    (
        1,
        b'{"obj":{},"extra":false}',
        [("type", "/dependentSchemas/obj/properties/extra/type", 18, "/extra")],
    ),
    (1, b'{"other":true}', []),
    (2, b'{"a":1}', []),
    (2, b'{"b":"x"}', []),
    (2, b'{"a":1,"b":2}', [("type", "/unevaluatedProperties/type", 11, "/b")]),
    (2, b'{"b":"x","a":2}', []),
    (2, b'{"b":"x","a":"bad"}', [("type", "/unevaluatedProperties/type", 13, "/a")]),
    (2, b'{"a":1,"b":"x"}', []),
    (3, b'[1,"x"]', []),
    (3, b'[1,"x",true]', []),
    (3, b'[1,"x",2]', [("type", "/unevaluatedItems/type", 7, "/2")]),
    (3, b'[1,"x",false,true]', []),
    (3, b'[1,"x","y"]', []),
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
class RuntimeCoverage(unittest.TestCase):
    def test_coverage_v5_v6_parity(self):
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
