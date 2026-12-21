"""Compiler-free regression tests for the opt-in schema validator profile."""

import json
import unittest

import admission as a
import generate as g


def schema(value, *, extended=True):
    raw = value if isinstance(value, bytes) else g.encode(value)
    return a.Schema(raw, extended=extended)


def emit(value):
    generator = g.Generator(schema(value))
    return generator, generator.source().decode()


class Extended(unittest.TestCase):
    def refusal(self, value, code, path=None, *, extended=True):
        with self.assertRaises(a.Refusal) as failure:
            schema(value, extended=extended)
        self.assertEqual(failure.exception.code, code)
        if path is not None:
            self.assertEqual(failure.exception.path, path)

    def test_explicit_opt_in(self):
        for value, code in [
            ({"type": ["integer", "null"]}, "type"),
            ({"title": "Metadata"}, "keyword"),
            ({"pattern": "x"}, "keyword"),
            ({"items": True}, "keyword"),
            ({"type": "object", "additionalProperties": {}}, "additional"),
            (
                {"$defs": {"s": True}, "$ref": "#/$defs/s", "type": "string"},
                "reference-siblings",
            ),
            (b'{"type":"string","maxLength":1.0}', "integer-literal-required"),
        ]:
            with self.subTest(value=value):
                emit(value)
                self.refusal(value, code, extended=False)

    def test_table_profile_and_binding(self):
        # Hold every other byte constant to isolate the protocol change.
        base = dict(
            schema=g.digest(b"true"),
            source=g.digest(b"validator"),
            integer=g.digest(b"exact"),
            errors=[["ok", ""], ["document", ""], ["limit", ""], ["type", "/type"]],
        )
        bindings = []
        wires = []
        for version in (1, 2):
            report = dict(base, protocol=f"semaprax.schema.v{version}")
            binding = g.digest(g.encode(report))
            report["binding"] = binding
            wire = g.pack(report)
            self.assertEqual(json.loads(wire)[0], f"spx.schema.{version}")
            self.assertEqual(g.unpack(wire, binding), report)
            bindings.append(binding)
            wires.append(wire)
        self.assertNotEqual(*bindings)
        for wire, stale in zip(wires, reversed(bindings)):
            with self.assertRaises(a.Refusal) as failure:
                g.unpack(wire, stale)
            self.assertEqual(failure.exception.code, "stale")
        for field in ("schema", "source", "integer", "errors", "protocol"):
            value = {
                "errors": base["errors"][:-1],
                "protocol": "semaprax.schema.v1",
            }.get(field, g.digest(b"changed"))
            with self.subTest(field=field), self.assertRaises(a.Refusal) as failure:
                g.unpack(g.pack({**report, field: value}), binding)
            self.assertEqual(failure.exception.code, "stale")

    def test_unions(self):
        for invalid in [
            [],
            ["string", "string"],
            ["any"],
            [False],
            [[]],
            [None],
            list(a.FAMILIES) + ["null"],
        ]:
            self.refusal({"type": invalid}, "type", "/type")
        gen, source = emit({"type": ["integer", "null", "boolean"], "minimum": -2})
        self.assertIn("tag == 4 || tag == 7 || tag == 5 || tag == 6", source)
        self.assertLess(
            source.index("err == 0 && tag == 4"),
            source.index("!fits(input, pos, stop)"),
        )
        self.assertIn(["minimum", "/minimum"], gen.rows)
        self.assertIn(["integer", "/type"], gen.rows)
        _, source = emit({"type": list(a.FAMILIES)})
        self.assertNotIn("fits(", source)
        for types in (["number", "null"], ["integer", "number"]):
            _, source = emit({"type": types, "maximum": 1})
            self.assertIn("tag == 4 && compare_number(input, pos, 1) > 0", source)
            self.assertNotIn("!fits(", source)
            self.refusal({"type": types, "multipleOf": 1}, "keyword", "/multipleOf")
        _, source = emit({"enum": [True, 1, False, 0]})
        for tag in (4, 5, 6):
            self.assertIn(f"kind(input, pos) == {tag}", source)

    def test_instance_guards_and_conditional_required(self):
        gen, source = emit(
            {
                "properties": {"a": True},
                "minItems": 1,
                "maxLength": 5,
                "pattern": "abc",
                "if": {"required": ["a"]},
                "then": {"required": ["b"]},
            }
        )
        root = source.split('@id("schema.generated.rule1")')[0]
        for tag, probe in [
            (1, "first_member"),
            (2, "first_element"),
            (3, "scalar_count"),
        ]:
            self.assertRegex(root, rf"err == 0 && tag == {tag} \{{[^}}]*{probe}\(")
        self.assertIn("tag == 3 && !pattern0(input, pos)", root)
        self.assertIn(
            f"if {gen.call('/if')} == 0 {{ {gen.call('/then')} }} else {{ 0 }}", root
        )
        for path in ("/if/required/0", "/then/required/0"):
            self.assertIn(["required", path], gen.rows)

    def test_pointer_targets_and_siblings(self):
        target = "/$defs/a~1b~0/$defs/π x/prefixItems/1"
        gen, source = emit(
            {
                "$defs": {
                    "a/b~": {
                        "$defs": {"π x": {"prefixItems": [True, {"type": "string"}]}}
                    }
                },
                "$ref": "#%2F$defs/a~1b~0/$defs/%CF%80%20x/prefixItems/1",
                "minLength": 2,
            }
        )
        self.assertEqual(gen.schema.refs, {"": target})
        self.assertIn(gen.call(target), source)
        self.assertIn(["type", target + "/type"], gen.rows)
        self.assertIn(["minLength", "/minLength"], gen.rows)
        for ref in (
            "other",
            "https://example.org",
            "#a",
            "#/a~2",
            "#/%",
            "#/%GG",
            "#/%ff",
            "#/a b",
            "#/a#b",
        ):
            self.refusal({"$ref": ref}, "local-reference", "/$ref")
        for ref in (
            "#/prefixItems",
            "#/prefixItems/00",
            "#/prefixItems/1",
            "#/default",
        ):
            self.refusal(
                {"$ref": ref, "prefixItems": [True], "default": True},
                "missing-reference",
                "/$ref",
            )
        self.refusal({"$ref": "#"}, "cycle")
        self.refusal({"anyOf": [{"$ref": "#/anyOf/1"}, {"$ref": "#/anyOf/0"}]}, "cycle")

    def test_metadata_is_inert(self):
        metadata = {
            "title": "Name",
            "description": "free text",
            "$comment": "private",
            "default": {"$ref": "https://example.org"},
            "examples": [{"typo": 1}],
            "readOnly": True,
            "writeOnly": False,
            "deprecated": True,
        }
        original = {"type": "string", "minLength": 1}
        plain, source = emit(original)
        annotated, annotated_source = emit({**original, **metadata})
        self.assertEqual(plain.rows, annotated.rows)
        self.assertEqual(source, annotated_source)
        for keyword in metadata.keys() - {"default"}:
            self.refusal({keyword: 1}, "annotation", "/" + keyword)
        for keyword in ("descripton", "format", "$id", "example"):
            self.refusal({keyword: "anything"}, "keyword", "/" + keyword)

    def test_object_keys_overlap_and_fallback(self):
        gen, source = emit(
            {
                "$defs": {"value": {"items": {"type": "integer"}}},
                "properties": {"a/~": {"const": 1}},
                "propertyNames": {"minLength": 0, "enum": ["", "a/~"], "pattern": "^"},
                "patternProperties": {
                    "^a": {"minimum": 0, "type": "integer"},
                    "/~": {"type": "number"},
                },
                "additionalProperties": {"$ref": "#/$defs/value"},
            }
        )
        paths = [
            "/properties/a~1~0",
            "/patternProperties/~1~0",
            "/patternProperties/^a",
            "/additionalProperties",
        ]
        calls = [gen.call(path, "member_value(input, cursor)") for path in paths]
        self.assertIn(gen.call("/propertyNames", "cursor"), source)
        self.assertEqual(
            [source.index(call) for call in calls],
            sorted(source.index(call) for call in calls),
        )
        for key in ("minLength", "enum", "pattern"):
            self.assertIn([key, "/propertyNames/" + key], gen.rows)
        for i, pattern in enumerate(("/~", "^a")):
            self.assertIn(
                f"let match{i} = err == 0 && {gen.pattern(pattern, 'cursor')}", source
            )
            self.assertIn(f"(match{i}) {{ {calls[i + 1]} }}", source)
        self.assertIn("(!hit0 && !match0 && !match1) { " + calls[-1], source)
        self.assertIn(["integer", "/$defs/value/items/type"], gen.rows)
        self.assertNotIn(["additionalProperties", "/additionalProperties"], gen.rows)
        for flag in (True, False):
            gen, _ = emit({"propertyNames": True, "additionalProperties": flag})
            self.assertEqual(
                ["additionalProperties", "/additionalProperties"] in gen.rows, not flag
            )
        self.refusal({"propertyNames": []}, "schema", "/propertyNames")
        self.refusal(
            {"additionalProperties": []}, "additional", "/additionalProperties"
        )
        self.refusal(
            {"patternProperties": []}, "patternProperties", "/patternProperties"
        )
        self.refusal(
            {"patternProperties": {"/~(": True}},
            "pattern-syntax",
            "/patternProperties/~1~0(",
        )

    def test_graph_limits(self):
        defs = {f"d{i}": True for i in range(383)}
        value = {"$defs": defs}
        gen, source = emit(value)
        self.assertEqual(len(gen.schema.nodes), 384)
        # Reusing identical true validators must not discount admission nodes.
        self.assertEqual(len(gen.shared), 382)
        self.assertEqual(source.count("fn rule"), 2)
        self.assertEqual(
            {gen.call(path) for path in gen.shared}, {gen.call("/$defs/d0")}
        )
        self.refusal(value, "nodes", extended=False)
        defs["extra"] = True
        self.refusal(value, "nodes")
        self.refusal(b"true" + b" " * (65536 - 3), "schema-size")
        chain = True
        for _ in range(23):
            chain = {"not": chain}
        schema(chain)
        self.refusal({"not": chain}, "depth")
        defs = {"d0": True}
        for i in range(1, 5):
            defs[f"d{i}"] = {"allOf": [{"$ref": f"#/$defs/d{i - 1}"}] * 8}
        self.refusal({"$defs": defs}, "expansion")
        self.refusal(
            {"$defs": {str(i): {"pattern": str(i)} for i in range(33)}}, "pattern-count"
        )
        # Distinct literals cannot share the same generated byte comparator.
        heavy = {
            str(i): {"enum": [f"{i:011d}{j}" for j in range(8)]} for i in range(360)
        }
        large = schema({"$defs": heavy})
        with self.assertRaises(a.Refusal) as failure:
            g.Generator(large).source()
        self.assertEqual(failure.exception.code, "output-limit")

    def test_exact_decimal_constants(self):
        for literal, expected in (
            ("-0.00e100000", 0),
            ("1.20e+1", 12),
            ("123400e-2", 1234),
            ("-9223372036854775808.0", -(1 << 63)),
            ("92233720368547758070e-1", (1 << 63) - 1),
            ("1." + "0" * 5000, 1),
            ("9007199254740993.0", 9007199254740993),
        ):
            with self.subTest(literal=literal[:48]):
                raw = ('{"const":' + literal + "}").encode()
                self.assertEqual(schema(raw).nodes[""]["const"], expected)
                self.assertEqual(emit(raw)[1], emit({"const": expected})[1])
                self.refusal(raw, "integer-literal-required", extended=False)
        for literal in (
            "9223372036854775808.0",
            "-9223372036854775809.0",
            "1e1000000000",
            "1e-1000000000",
            "1e" + "9" * 200,
            "1." + "0" * 5000 + "1",
            "-0.1",
            "9007199254740992.01",
            "NaN",
            "Infinity",
        ):
            with self.subTest(literal=literal[:48]):
                self.refusal(
                    ('{"const":' + literal + "}").encode(), "integer-literal-required"
                )
        self.refusal(b'{"enum":[1,1.0]}', "repeated-value", "/enum/1")

    def test_integral_size_bounds(self):
        for prefix in ("min", "max"):
            for suffix in ("Length", "Items", "Properties"):
                keyword = prefix + suffix
                with self.subTest(keyword=keyword):

                    def raw(literal):
                        return ('{"' + keyword + '":' + literal + "}").encode()

                    self.assertEqual(emit(raw("2.0"))[1], emit({keyword: 2})[1])
                    schema(raw("655350e-1"))
                    self.refusal(raw("2.00001"), "integer-literal-required")
                    for outside in ("65536.0", "-1.0"):
                        self.refusal(raw(outside), "bound", "/" + keyword)

    def test_coverage_in_negated_alternatives(self):
        for group in ("anyOf", "allOf", "oneOf"):
            with self.subTest(group=group):
                gen, source = emit(
                    {
                        "not": {
                            "properties": {"direct": True},
                            group: [
                                {"properties": {"a": {"type": "integer"}}},
                                {"patternProperties": {"^b": True}},
                                {"additionalProperties": False},
                            ],
                            "unevaluatedProperties": False,
                        }
                    }
                )
                self.assertIn(["not", "/not"], gen.rows)
                self.assertIn(
                    ["unevaluatedProperties", "/not/unevaluatedProperties"], gen.rows
                )
                for i in range(3):
                    # An anyOf success must not short-circuit the other probes.
                    call = gen.call(f"/not/{group}/{i}")
                    self.assertEqual(source.count(call), 1)
                    self.assertIn(
                        f"let result_{group}{i} = if err == 0 {{ {call} }}", source
                    )
                self.assertIn("true && (" + gen.literal("direct", "cursor"), source)
                self.assertIn(
                    f"result_{group}0 == 0 && (" + gen.literal("a", "cursor"), source
                )
                self.assertIn(
                    f"result_{group}1 == 0 && (" + gen.pattern("^b", "cursor"), source
                )
                self.assertIn(f"|| result_{group}2 == 0)", source)
        gen, source = emit(
            {"required": ["x"], "propertyNames": True, "unevaluatedProperties": False}
        )
        self.assertIn(["unevaluatedProperties", "/unevaluatedProperties"], gen.rows)
        self.assertIn("!(false)", source)
        # Only the required check looks at x. It contributes no coverage.
        self.assertEqual(source.count(gen.literal("x", "cursor")), 1)

    def test_coverage_reference(self):
        value = {
            "$defs": {
                "record": {"properties": {"a": True}, "patternProperties": {"^b": True}}
            },
            "$ref": "#/$defs/record",
            "properties": {"c": True},
            "unevaluatedProperties": False,
        }
        gen, source = emit(value)
        self.assertIn(gen.literal("a", "cursor"), source)
        self.assertIn(gen.literal("c", "cursor"), source)
        self.assertIn(["unevaluatedProperties", "/unevaluatedProperties"], gen.rows)
        for target in (
            {"anyOf": [True]},
            {"if": True, "then": True},
            {"dependentSchemas": {"a": True}},
            {"unevaluatedProperties": False},
        ):
            value["$defs"] = {"record": target, "other": True}
            self.refusal(value, "coverage", "/unevaluatedProperties")
        value["$defs"] = {"record": {"$ref": "#/$defs/record"}}
        self.refusal(value, "cycle")

    def test_coverage_reference_chains_and_branches(self):
        value = {
            "$defs": {
                "tail": {"properties": {"tail": True}},
                "head": {"$ref": "#/$defs/tail", "properties": {"head": True}},
            },
            "$ref": "#/$defs/head",
            "unevaluatedProperties": False,
        }
        gen, source = emit(value)
        for name in ("head", "tail"):
            self.assertIn(gen.literal(name, "cursor"), source)
        for group in ("allOf", "anyOf", "oneOf"):
            branch_value = {
                "$defs": value["$defs"],
                group: [{"$ref": "#/$defs/head", "properties": {"own": True}}],
                "unevaluatedProperties": False,
            }
            gen, source = emit(branch_value)
            for name in ("head", "tail", "own"):
                self.assertIn(
                    f"result_{group}0 == 0 && ({gen.literal(name, 'cursor')}",
                    source,
                )
            branch_value["$defs"]["tail"] = {"anyOf": [True]}
            self.refusal(branch_value, "coverage", "/unevaluatedProperties")
            branch_value["$defs"]["tail"] = {"properties": {"tail": True}}
        value["$defs"]["tail"] = {"$ref": "#/$defs/head"}
        self.refusal(value, "cycle")

    def test_coverage_refusals(self):
        closed = {"unevaluatedProperties": False}
        opaque = [
            {"if": True, "then": True},
            {"$ref": "#"},
            {"dependentSchemas": {"a": True}},
        ]
        for branch in opaque:
            self.refusal({**closed, **branch}, "coverage", "/unevaluatedProperties")
        for branch in opaque + [
            closed,
            {"oneOf": [True]},
            {"anyOf": [True]},
            {"allOf": [True]},
        ]:
            self.refusal(
                {**closed, "anyOf": [branch]}, "coverage", "/unevaluatedProperties"
            )
        for invalid in (True, {}, 0):
            self.refusal(
                {"unevaluatedProperties": invalid}, "coverage", "/unevaluatedProperties"
            )
        self.refusal(closed, "keyword", "/unevaluatedProperties", extended=False)
