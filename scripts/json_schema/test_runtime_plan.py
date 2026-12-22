"""Runtime admission, replay, and real process boundaries."""

import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from admission import Refusal
import build_runtime
import diagnostics
import runtime_plan
import runtime_session
from table import digest, encode, pack, unpack
from test_resources_v4 import bundle

HERE = Path(__file__).resolve().parent


class AdmissionTests(unittest.TestCase):
    def test_refusals(self):
        for raw, code, path in [
            (b'{"unknownKeyword":true}', "keyword", "/unknownKeyword"),
            (
                b'{"$defs":{"bad":{"pattern":"["}}}',
                "pattern-syntax",
                "/$defs/bad/pattern",
            ),
            (b'{"items":{"$ref":"#","type":"array"}}', "cycle", None),
        ]:
            with self.subTest(raw=raw), self.assertRaises(Refusal) as error:
                runtime_plan.lower(raw)
            self.assertEqual(error.exception.code, code)
            if path is not None:
                self.assertEqual(error.exception.path, path)

    def test_table_and_packet(self):
        schema = b'{"type":"array"}'
        data, rows = runtime_plan.lower(schema)
        self.assertEqual((data, rows), runtime_plan.lower(schema))
        self.assertEqual(data, bytes.fromhex("000a 0001 000a 0003 0002"))
        report = runtime_plan.bind(
            schema, data, rows, digest(b"engine"), build_runtime.identities()
        )
        binding = report["binding"]
        wire = pack(report)
        self.assertEqual(unpack(wire, binding), report)
        packet = diagnostics.packet(report, b"0", [3 * 4096, 0])
        self.assertEqual(
            json.loads(diagnostics.expand(packet, report, binding, b"0"))["errors"][0][
                "schemaPath"
            ],
            "/type",
        )
        for key in ("engine", "runtime.spx", "native_driver.c"):
            table = json.loads(wire)
            table[5][key] = digest(b"stale")
            with self.assertRaises(Refusal):
                unpack(encode(table), binding)
            del table[5][key]
            with self.assertRaises(Refusal):
                unpack(encode(table), binding)
        for raw, pin, doc in [
            (packet, binding, b"1"),
            (packet, digest(b"x"), b"0"),
            (packet + b" ", binding, b"0"),
        ]:
            with self.assertRaises(Refusal):
                diagnostics.expand(raw, report, pin, doc)

    def test_bound_plan_and_resources(self):
        # Unicode classes carry the pinned letter boundaries in the data.
        large = {
            "allOf": [
                {
                    "patternProperties": {
                        rf"^\p{{L}}{i}": True for i in range(start, start + 12)
                    }
                }
                for start in (0, 12)
            ]
        }
        with self.assertRaises(Refusal) as failure:
            runtime_plan.lower(encode(large))
        self.assertEqual(failure.exception.code, "plan-size")
        for reference in (
            "https://other.example/base",
            "./missing",
            "file:///tmp/schema",
        ):
            with self.subTest(reference=reference), self.assertRaises(Refusal):
                runtime_plan.lower(encode(dict(bundle(), **{"$ref": reference})))

    def test_no_overwrite(self):
        with tempfile.TemporaryDirectory(dir=HERE) as name:
            path = Path(name)
            output = path / "existing"
            output.write_bytes(b"keep")
            with self.assertRaises(Refusal):
                build_runtime.build(output, output, output, path, output)
            self.assertEqual(output.read_bytes(), b"keep")


@unittest.skipUnless(
    os.getenv("ENGINE") and os.getenv("ENGINE_PIN"), "pinned ENGINE required"
)
class LiveTests(unittest.TestCase):
    def test_descent_and_override(self):
        resource = bundle()
        resource["unevaluatedProperties"] = False
        cases = [
            (
                b'{"type":"array","items":{"$ref":"#"}}',
                b"[[[]],[]]",
                b"[[1],[2]]",
                ["/0/0", "/1/0"],
            ),
            (
                b'{"type":"object","properties":{"next":{"$ref":"#"}}}',
                b'{"next":{"next":{}}}',
                b'{"next":{"next":0}}',
                ["/next/next"],
            ),
            (encode(resource), b'{"x":0}', b'{"other":0}', ["/other"]),
            (
                b'{"allOf":[{"additionalProperties":true}],"unevaluatedProperties":false,"required":["x"]}',
                b'{"x":0,"other":1}',
                b"{}",
                [""],
            ),
        ]
        with tempfile.TemporaryDirectory(dir=HERE) as name:
            root = Path(name)
            with runtime_session.engine_factory(
                Path(os.environ["ENGINE"]), os.environ["ENGINE_PIN"], root
            ) as prepare:
                for schema, valid, invalid, paths in cases:
                    with self.subTest(schema=schema):
                        session = prepare(schema, root)
                        ok, words = session.run([valid, invalid])
                        self.assertEqual(ok, [0])
                        packet = diagnostics.packet(session.report, invalid, words)
                        errors = json.loads(
                            diagnostics.expand(
                                packet, session.report, session.binding, invalid
                            )
                        )["errors"]
                        self.assertEqual([e["instancePath"] for e in errors], paths)

    def test_new_schemas_and_failed_frame(self):
        def request(schema):
            return encode(
                dict(
                    schemas=[base64.b64encode(schema).decode()],
                    documents=[dict(schema=0, document="MA==")],
                )
            )

        with tempfile.TemporaryDirectory(dir=HERE) as work:
            result = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    HERE / "validate_batch.py",
                    "--session",
                    "--engine",
                    os.environ["ENGINE"],
                    "--engine-pin",
                    os.environ["ENGINE_PIN"],
                    "--scratch",
                    work,
                ],
                input=b"".join(
                    map(
                        request,
                        [
                            b"true",
                            b"false",
                            b"true",
                            b'{"unknownKeyword":true}',
                            b"true",
                        ],
                    )
                ),
                capture_output=True,
                timeout=10,
            )
            self.assertEqual(result.returncode, 2)
            self.assertEqual(
                json.loads(result.stderr),
                {"error": "keyword", "path": "/unknownKeyword"},
            )
            frames = list(map(json.loads, result.stdout.splitlines()))
            self.assertEqual(
                [[e["keyword"] for e in f[0]["errors"]] for f in frames],
                [[], ["false"], []],
            )
            self.assertEqual(list(Path(work).iterdir()), [])

    def test_refuse_and_cleanup(self):
        for schema, pin, error in [
            (b"{}", digest(b"wrong"), "engine-pin"),
            (b'{"pattern":"["}', os.environ["ENGINE_PIN"], "pattern-syntax"),
        ]:
            with (
                self.subTest(error=error),
                tempfile.TemporaryDirectory(dir=HERE) as work,
            ):
                request = encode(
                    dict(
                        schemas=[base64.b64encode(schema).decode()],
                        documents=[dict(schema=0, document="MA==")],
                    )
                )
                result = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / "validate_batch.py",
                        "--engine",
                        os.environ["ENGINE"],
                        "--engine-pin",
                        pin,
                        "--scratch",
                        work,
                    ],
                    input=request,
                    capture_output=True,
                    timeout=10,
                )
                self.assertEqual((result.returncode, result.stdout), (2, b""))
                self.assertEqual(json.loads(result.stderr)["error"], error)
                self.assertEqual(list(Path(work).iterdir()), [])

    def test_truncation_and_stale_plan(self):
        with tempfile.TemporaryDirectory(dir=HERE) as name:
            root = Path(name)
            with runtime_session.engine_factory(
                Path(os.environ["ENGINE"]), os.environ["ENGINE_PIN"], root
            ) as prepare:
                session = prepare(b'{"items":false}', root)
                docs = [
                    json.dumps([0] * n, separators=(",", ":")).encode()
                    for n in (64, 65)
                ]
                for index, (doc, words) in enumerate(
                    zip(docs, session.run(docs), strict=True)
                ):
                    raw = diagnostics.packet(session.report, doc, words)
                    result = json.loads(
                        diagnostics.expand(raw, session.report, session.binding, doc)
                    )
                    self.assertIs(result["truncated"], bool(index))
                    self.assertEqual(
                        [(e["instancePath"], e["offset"]) for e in result["errors"]],
                        [(f"/{n}", 1 + 2 * n) for n in range(64)],
                    )
                session.plan = b"\x00\x02"
                with self.assertRaises(Refusal):
                    session.run([b"null"])
