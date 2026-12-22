"""Admission, value identity and evidence isolation in the structural profile."""

from copy import deepcopy
import json
import os
from pathlib import Path
import tempfile
import unittest

import generate as g
import responses
from structural import Number, divisor, render
import test_generate


def generate(raw):
    gen = g.Generator(g.Schema(raw, structural=True))
    return gen, gen.source()


class Structural(unittest.TestCase):
    def refusal(self, raw, code, path=""):
        with self.assertRaises(g.Refusal) as error:
            generate(raw)
        self.assertEqual((error.exception.code, error.exception.path), (code, path))

    def test_domain(self):
        for raw in (
            b"1e00010000",
            b"-0e-10000",
            b"1.0e+9999",
            b"1.0" + b"9" * 38,
            b"9" * 500,
        ):
            gen, source = generate(b'{"const":' + raw + b"}")
            self.assertIn((False, raw), gen.constants)
            self.assertIn(b"within_domain(input)", source)
        for exponent in (b"10001", b"-10001", b"+99999999999999999999999"):
            self.refusal(b'{"const":1e' + exponent + b"}", "exponent")
        self.refusal(b'{"enum":[' + b"7" * 4097 + b"]}", "number-size")
        self.refusal(b'{"const":"' + b"A" * 4095 + b'"}', "value-size", "/const")
        self.refusal(
            b'{"const":' + b"[" * 33 + b"0" + b"]" * 33 + b"}", "value-depth", "/const"
        )
        self.refusal(b'{"const":NaN}', "integer-literal-required")
        self.refusal(rb'{"const":{"a":1,"\u0061":2}}', "duplicate-key")
        self.refusal(rb'{"enum":["\ud800"]}', "invalid-json")

    def test_equivalent_enums(self):
        for pair in (
            b"-0.0,0e7",
            b"1e400,10e399",
            b"[1.230],[123e-2]",
            rb'{"k":[3,4],"z":5},{"z":5.0,"\u006b":[3.0,4e0]}',
            rb'"\u00e9","' + "é".encode() + b'"',
        ):
            self.refusal(b'{"enum":[' + pair + b"]}", "repeated-value", "/enum/1")
        generate(
            b'{"enum":[true,1,false,0,null,[],{},9007199254740992.0,9007199254740993.0]}'
        )
        self.refusal(g.encode({"enum": list(range(17))}), "values", "/enum")
        self.refusal(b'{"enum":"no"}', "values", "/enum")
        self.assertIn(b"!(false)", generate(b'{"enum":[]}')[1])

    def test_numeric_bounds_and_counts(self):
        for raw, code in [
            (b"true", "bound"),
            (b"0", "bound"),
            (b"-1", "bound"),
            (b"1e-10000", "ok"),
            (b"10e10000", "divisor"),
            (b"123456789012345678", "divisor"),
        ]:
            schema = b'{"multipleOf":' + raw + b"}"
            if code == "ok":
                generate(schema)
            else:
                self.refusal(schema, code, "/multipleOf")
        self.assertEqual(divisor(Number("100.25000e-2"), ""), (10025, -4))
        self.assertEqual(divisor(Number("1000000000000000000"), ""), (1, 18))
        self.refusal(b'{"maxLength":1.1}', "bound", "/maxLength")
        self.refusal(b'{"minimum":"2"}', "bound", "/minimum")
        self.refusal(b'{"uniqueItems":1}', "unique", "/uniqueItems")
        self.assertIn(b"size < 2usize", generate(b'{"minItems":20e-1}')[1])
        self.assertNotIn(b"unique(input", generate(b'{"uniqueItems":false}')[1])

    def test_constant_data_is_inert(self):
        value = {
            "$ref": "https://example.invalid",
            "$defs": {"x": True},
            "pattern": "(?=abc)",
            "text": '"}); fn evil() -> i64 {',
        }
        gen, source = generate(g.encode({"const": value}))
        self.assertEqual(len(gen.schema.nodes), 1)
        self.assertEqual(gen.schema.refs, {})
        self.assertNotIn(b"evil", source)
        self.assertIn((False, render(value).encode()), gen.constants)
        self.refusal(
            b'{"const":{"id":true},"$ref":"#/const/id"}', "missing-reference", "/$ref"
        )
        self.refusal(
            b'{"properties":{"x/y":{"uniqueItems":[]}}}',
            "unique",
            "/properties/x~1y/uniqueItems",
        )

    def test_sharing_keeps_types_and_lexemes(self):
        raw = (
            b'{"$defs":{'
            + b",".join(
                b'"d%d":{"const":' % i
                + (b"1.0", b'"1.0"', b"1e0", b"true")[i % 4]
                + b"}"
                for i in range(72)
            )
            + b"}}"
        )
        gen, source = generate(raw)
        self.assertEqual(len(gen.constants), 4)
        self.assertEqual(len(gen.shared), 68)
        self.assertEqual(generate(raw)[1], source)
        for path, (target, *_) in gen.shared.items():
            self.assertEqual(gen.schema.nodes[path], gen.schema.nodes[target])

    def test_v1_v2_remain_closed(self):
        for raw in (
            b'{"enum":[]}',
            b'{"uniqueItems":true}',
            b'{"type":"integer","multipleOf":0.5}',
            b'{"const":{}}',
        ):
            for mode in (False, True):
                with self.assertRaises(g.Refusal):
                    g.Schema(raw, extended=mode)


@unittest.skipUnless(os.environ.get("SPX"), "Set SPX for a checked generation")
class Protocol(unittest.TestCase):
    invoke = test_generate.Protocol.invoke

    def test_binding_and_wire(self):
        raw = b'{"enum":[null,{"k":true},[1e50]]}'
        with tempfile.TemporaryDirectory() as work:
            source, report = g.compile_module(
                raw, Path(os.environ["SPX"]), Path(work), structural=True
            )
        binding = report["binding"]
        self.assertEqual(report["protocol"], "semaprax.schema.v3")
        self.assertEqual(report["source"], g.digest(source))
        self.assertEqual(
            report["support"],
            {n: g.digest((g.HERE / n).read_bytes()) for n in g.SUPPORT},
        )
        wire = g.pack(report)
        self.assertEqual(g.unpack(wire, binding), report)
        self.assertEqual(self.invoke(raw, "--structural", "--table"), wire)
        for name in g.SUPPORT:
            bad = deepcopy(report)
            bad["support"][name] = g.digest(b"changed")
            with self.assertRaises(g.Refusal):
                g.unpack(g.pack(bad), binding)
            with self.assertRaises(g.Refusal):
                responses.sparse(bad, [0, 3])
        for version in ("spx.schema.1", "spx.schema.2"):
            rows = json.loads(wire)
            rows[0] = version
            with self.assertRaises(g.Refusal):
                g.unpack(g.encode(rows), binding)
        self.assertEqual(
            json.loads(self.invoke(raw, "--structural", "--explain", binding, "3"))[
                "path"
            ],
            "/enum",
        )
        result = self.invoke(
            raw + b" ", "--structural", "--explain", binding, "3", status=1
        )
        self.assertEqual(json.loads(result)["error"], "stale")
