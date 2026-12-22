"""Hostile schemas, deterministic lowering, CLI binding and source authority."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import generate as g
import admission as a


class Admission(unittest.TestCase):
    def refusal(self, raw, code, path=None):
        with self.assertRaises(a.Refusal) as failure:
            a.Schema(raw)
        self.assertEqual(failure.exception.code, code)
        if path is not None:
            self.assertEqual(failure.exception.path, path)

    def test_strict_input(self):
        for raw, code in [
            (b"", "schema-size"),
            (b"true" + b" " * 16381, "schema-size"),
            (b"{}{}", "invalid-json"),
            (b"\xff", "invalid-json"),
            (
                rb'{"type":"object","properties":{"a":true,"\u0061":false}}',
                "duplicate-key",
            ),
            (rb'{"\ud800":1}', "invalid-json"),
            (b'{"x":NaN}', "integer-literal-required"),
            (b'{"maximum":1.5}', "integer-literal-required"),
            (b"[" * 1400 + b"]" * 1400, "invalid-json"),
            (b"null", "schema"),
        ]:
            with self.subTest(raw=raw[:64]):
                self.refusal(raw, code)

    def test_profile(self):
        for obj, error, path in [
            ({"type": ["object"]}, "type", "/type"),
            ({"$schema": "other"}, "dialect", "/$schema"),
            ({"items": True}, "keyword", "/items"),
            ({"type": "integer", "minimum": True}, "bound", "/minimum"),
            ({"type": "integer", "maximum": 2**63}, "bound", "/maximum"),
            ({"type": "integer", "multipleOf": 0}, "bound", "/multipleOf"),
            ({"type": "array", "minItems": -1}, "bound", "/minItems"),
            (
                {"type": "object", "additionalProperties": {}},
                "additional",
                "/additionalProperties",
            ),
            ({"type": "object", "required": ["a", "a"]}, "required", "/required"),
            (
                {"type": "object", "properties": {"~/": {"unknown": 1}}},
                "keyword",
                "/properties/~0~1/unknown",
            ),
            ({"type": "object", "required": ["界" * 22]}, "name", "/required/0"),
            ({"type": "integer", "anyOf": []}, "group", "/anyOf"),
            ({"oneOf": [True] * 9}, "group", "/oneOf"),
            ({"$defs": {"ignored": {"type": "int"}}}, "type", "/$defs/ignored/type"),
        ]:
            with self.subTest(obj=obj):
                self.refusal(g.encode(obj), error, path)

    def test_no_external_or_ambiguous_references(self):
        for ref in (
            "https://example.invalid/x",
            "file:///tmp/x",
            "../x",
            "#",
            "#/$defs/a~2b",
            "#/$defs/a%20",
            "#/$defs/a/b",
            None,
        ):
            self.refusal(g.encode({"$ref": ref}), "local-reference", "/$ref")
        self.refusal(b'{"$ref":"#/$defs/x"}', "missing-reference", "/$ref")
        self.refusal(b'{"$ref":"#/$defs/x","not":true}', "reference-siblings", "/$ref")
        self.refusal(
            b'{"$defs":{"a":{"$ref":"#/$defs/b"},"b":{"$ref":"#/$defs/a"}}}', "cycle"
        )

    def test_branch_and_value_admission(self):
        for obj, error in [
            ({"if": True}, "conditional"),
            ({"then": True}, "conditional"),
            ({"else": True}, "conditional"),
            (
                {"if": True, "then": False, "else": {"$ref": "#/$defs/unused"}},
                "missing-reference",
            ),
            ({"const": 2**63}, "scalar"),
            ({"const": "ü" * 33}, "scalar"),
            ({"enum": []}, "values"),
            ({"enum": [False, False]}, "repeated-value"),
            ({"enum": [1, {}]}, "scalar"),
        ]:
            with self.subTest(obj=obj):
                self.refusal(g.encode(obj), error)
        a.Schema(b'{"enum":[true,1,false,0]}')

    def test_table_is_canonical_and_bound(self):
        rows = [
            ["ok", ""],
            ["document", ""],
            ["limit", ""],
            ["type", "/type"],
            ["false", ""],
            ["integer", "/properties/x/type"],
        ]
        base = dict(
            protocol="semaprax.schema.v1",
            schema=g.digest(b"s"),
            source=g.digest(b"v"),
            integer=g.digest(b"i"),
            errors=rows,
        )
        binding = g.digest(g.encode(base))
        report = base | dict(binding=binding)
        raw = g.pack(report)
        self.assertEqual(g.unpack(raw, binding), report)
        for bad in (
            raw[:-1],
            raw + b" ",
            raw + b"null",
            b"[]",
            bytes([255]),
            raw.replace(b'"/type"', b'["type","/type"]'),
            raw.replace(b'"/type"', b'"/enum"'),
            raw.replace(b'"/type"', b"false"),
            raw.replace(base["schema"].encode(), base["integer"].encode()),
        ):
            with self.subTest(bad=bad[:20]), self.assertRaises(a.Refusal):
                g.unpack(bad, binding)
        with self.assertRaises(a.Refusal):
            g.unpack(raw, base["integer"])

    def test_expansion(self):
        def ref(n):
            return {"$ref": f"#/$defs/r{n}"}

        schema = {"$defs": {"r0": True}, **ref(3)}
        for i in range(1, 4):
            schema["$defs"][f"r{i}"] = {"allOf": [ref(i - 1)] * 8}
        self.refusal(g.encode(schema), "expansion")
        self.refusal(g.encode({"$defs": {str(i): True for i in range(64)}}), "nodes")
        node = True
        for _ in range(12):
            node = {"not": node}
        self.refusal(g.encode(node), "depth")

    def test_user_names_cannot_introduce_source(self):
        attack = '"; } @id("injected")\n'
        obj = {"properties": {attack: True, "/": False}, "type": "object"}
        a1 = g.Generator(a.Schema(g.encode(obj)))
        a2 = g.Generator(a.Schema(json.dumps(obj).encode()))
        source = a1.source()
        self.assertNotIn(b"injected", source)
        self.assertEqual(source, a2.source())
        self.assertEqual(a1.rows, a2.rows)
        self.assertIn(["false", "/properties/~1"], a1.rows)


@unittest.skipUnless(os.environ.get("SPX"), "Set SPX to a compiler path")
class Protocol(unittest.TestCase):
    def invoke(self, raw, *args, status=0):
        with tempfile.TemporaryDirectory() as work:
            out = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    "-I",
                    g.__file__,
                    "--compiler",
                    os.environ["SPX"],
                    "--scratch",
                    work,
                    *args,
                ],
                input=raw,
                capture_output=True,
                timeout=90,
            )
            self.assertEqual(list(Path(work).iterdir()), [])
        self.assertEqual(out.returncode, status, out.stderr)
        self.assertEqual(out.stdout if status else out.stderr, b"")
        return out.stderr if status else out.stdout

    def test_binding_and_refusal(self):
        raw = b'{"type":"string","maxLength":5}'
        report = json.loads(self.invoke(raw))
        self.assertEqual(
            g.unpack(self.invoke(raw, "--table"), report["binding"]), report
        )
        source = self.invoke(raw, "--source")
        self.assertEqual(g.digest(source), report["source"])
        self.assertIn(b'@id("schema.generated.validate")', source)
        args = ["--explain", report["binding"], "4"]
        self.assertEqual(
            json.loads(self.invoke(raw, *args)),
            dict(code=4, rule="maxLength", path="/maxLength"),
        )
        self.assertEqual(
            json.loads(self.invoke(raw + b" ", *args, status=1))["error"], "stale"
        )
        args[-1] = "65535"
        self.assertEqual(
            json.loads(self.invoke(raw, *args, status=1))["error"], "unknown-code"
        )
        self.assertEqual(
            json.loads(
                self.invoke(b'{"allOf":[true,{"bad":1}]}', "--source", status=1)
            ),
            dict(error="keyword", path="/allOf/1/bad"),
        )

    def test_boolean_and_shared_definition(self):
        for raw in [
            b"false",
            b"true",
            b"{}",
            rb'{"$defs":{"a/b~":false},"$ref":"#/$defs/a~1b~0"}',
        ]:
            with self.subTest(raw=raw):
                self.invoke(raw, "--source")

    def test_decoded_discriminator_and_instance_limit(self):
        names = ["", '"', "a", "ab", "é", "ê"]
        schema = g.encode(
            dict(
                type="object",
                properties={key: {"const": i} for i, key in enumerate(names)},
                required=names,
                additionalProperties=False,
            )
        )
        document = g.encode({key: i for i, key in enumerate(names)})
        # Force the opening byte of "ab" and the literal quote through escapes.
        document = document.replace(b'"ab"', rb'"\u0061b"')
        literal = ", ".join(f"{n}u8" for n in document)
        entry = (
            g.PREAMBLE
            + f"""@id("schema.app.main")
fn main() -> i64
{{
    let raw = [{literal}];
    let input = array_as_slice(raw);
    let at_limit = bytes_zeroed(4096usize);
    let fits = bytes_as_slice(at_limit);
    let beyond = bytes_zeroed(4097usize);
    let oversized = bytes_as_slice(beyond);
    if validate(input) == 0 && validate(fits) == 1 && validate(oversized) == 2 {{ 0 }} else {{ 1 }}
}}
"""
        )
        with tempfile.TemporaryDirectory() as work:
            compiler = Path(os.environ["SPX"])
            g.compile_module(schema, compiler, Path(work))
            app = Path(work) / "app"
            (app / "src/app.spx").write_text(entry, encoding="utf-8")
            subprocess.run([compiler, "fmt", app], timeout=45, check=True)
            result = subprocess.run(
                [compiler, "run", app], timeout=45, check=True, capture_output=True
            )
            self.assertEqual(result.stdout, b"0\n")
