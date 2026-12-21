"""Translate admitted schemas into bounded data for schema.runtime.diagnose."""

from struct import pack

from admission import METADATA, Schema, expect, pointer
from structural import render, divisor
from table import STANDARD, digest, encode

MASK = dict(object=1, array=2, string=4, number=8, integer=8, boolean=16, null=32)
NUMERIC = {"minimum": 3, "exclusiveMinimum": 4, "maximum": 5, "exclusiveMaximum": 6}
COUNTS = {"Length": 7, "Items": 13, "Properties": 15}
KEYWORDS = {
    "$schema",
    "$defs",
    "$ref",
    "type",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "uniqueItems",
    "const",
    "enum",
    "allOf",
    "anyOf",
    "oneOf",
    "not",
    "if",
    "then",
    "else",
    "prefixItems",
    "contains",
    "minContains",
    "maxContains",
    "multipleOf",
    "propertyNames",
    "dependentRequired",
    "dependentSchemas",
    *NUMERIC,
    *METADATA,
    *(prefix + suffix for prefix in ("min", "max") for suffix in COUNTS),
}
LIMIT = 65535


class Plan:
    def __init__(self, schema):
        self.schema = schema
        self.rows = [row.copy() for row in STANDARD]
        self.code = []
        self.pool = bytearray()
        self.literals = {}
        self.visits = 0

    def emit(self, op, rule=None, path=None, arg=0, *, literal=False):
        code = 0
        if rule is not None:
            code = len(self.rows)
            self.rows.append([rule, path])
        if literal:
            raw = render(arg).encode() + b" "
            if raw not in self.literals:
                self.literals[raw] = len(self.pool)
                self.pool.extend(raw)
            arg = self.literals[raw]
        index = len(self.code)
        self.code.append([op, index + 1, code, arg, literal])
        expect(2 + 8 * len(self.code) + len(self.pool) <= LIMIT, "plan-size")
        return index

    def end(self, index):
        self.code[index][1] = len(self.code)

    def counts(self, node, path, family):
        for i, prefix in enumerate(("min", "max")):
            key = prefix + family
            if key in node:
                self.emit(COUNTS[family] + i, key, pointer(path, key), node[key])

    def visit(self, path, depth=0):
        self.visits += 1
        expect(self.visits <= 1024 and depth <= 32, "plan-expansion", path)
        node = self.schema.nodes[path]
        if type(node) is bool:
            if not node:
                self.emit(11, "false", path)
            return
        if "$ref" in node:
            self.visit(self.schema.refs[path], depth + 1)
        types = node.get("type", [])
        if isinstance(types, str):
            types = [types]
        if types:
            self.emit(1, "type", pointer(path, "type"), sum({MASK[t] for t in types}))

        props = node.get("properties", {})
        extra = node.get("additionalProperties", True)
        if props or extra is not True or "propertyNames" in node:
            group = self.emit(20)
            if "propertyNames" in node:
                arm = self.emit(25)
                self.visit(pointer(path, "propertyNames"), depth + 1)
                self.end(arm)
            for name in sorted(props):
                arm = self.emit(21, arg=name, literal=True)
                self.visit(pointer(pointer(path, "properties"), name), depth + 1)
                self.end(arm)
            if extra is not True:
                arm = self.emit(22)
                site = pointer(path, "additionalProperties")
                if extra is False:
                    self.emit(11, "additionalProperties", site)
                else:
                    self.visit(site, depth + 1)
                self.end(arm)
            self.end(group)
        for i, name in enumerate(node.get("required", [])):
            self.emit(
                23,
                "required",
                pointer(pointer(path, "required"), i),
                name,
                literal=True,
            )
        self.counts(node, path, "Properties")
        for key in ("dependentRequired", "dependentSchemas"):
            for name, value in sorted(node.get(key, {}).items()):
                site = pointer(pointer(path, key), name)
                block = self.emit(26, arg=name, literal=True)
                if key == "dependentRequired":
                    for i, target in enumerate(value):
                        self.emit(23, key, pointer(site, i), target, literal=True)
                else:
                    self.visit(site, depth + 1)
                self.end(block)
        prefix = node.get("prefixItems", [])
        for i in range(len(prefix)):
            block = self.emit(27, arg=i)
            self.visit(pointer(pointer(path, "prefixItems"), i), depth + 1)
            self.end(block)
        if "items" in node:
            block = self.emit(24, arg=len(prefix))
            self.visit(pointer(path, "items"), depth + 1)
            self.end(block)
        self.counts(node, path, "Items")
        if "contains" in node:
            for op, key in (
                (28, "minContains" if "minContains" in node else "contains"),
                (29, "maxContains"),
            ):
                if key in node:
                    block = self.emit(
                        op,
                        key,
                        pointer(path, key),
                        1 if key == "contains" else node[key],
                    )
                    self.visit(pointer(path, "contains"), depth + 1)
                    self.end(block)
        self.counts(node, path, "Length")
        if "integer" in types and "number" not in types:
            self.emit(2, "integer", pointer(path, "type"))
        for key, op in NUMERIC.items():
            if key in node:
                self.emit(op, key, pointer(path, key), node[key], literal=True)
        if "multipleOf" in node:
            site = pointer(path, "multipleOf")
            coefficient, power = divisor(node["multipleOf"], site)
            self.emit(
                35, "multipleOf", site, [coefficient, power + 10000], literal=True
            )
        if node.get("uniqueItems") is True:
            self.emit(12, "uniqueItems", pointer(path, "uniqueItems"))
        for op, key in ((9, "const"), (10, "enum")):
            if key in node:
                self.emit(op, key, pointer(path, key), node[key], literal=True)
        if "if" in node:
            group = self.emit(33)
            for i, key in enumerate(("if", "then", "else")):
                branch = self.emit(34, arg=i)
                if key in node:
                    self.visit(pointer(path, key), depth + 1)
                self.end(branch)
            self.end(group)
        for i in range(len(node.get("allOf", []))):
            self.visit(pointer(pointer(path, "allOf"), i), depth + 1)
        for op, key in ((30, "anyOf"), (31, "oneOf"), (32, "not")):
            if key not in node:
                continue
            site = pointer(path, key)
            group = self.emit(op, key, site)
            for child in (
                [site]
                if key == "not"
                else [pointer(site, i) for i in range(len(node[key]))]
            ):
                branch = self.emit(34)
                self.visit(child, depth + 1)
                self.end(branch)
            self.end(group)

    def finish(self):
        stop = 2 + len(self.code) * 8
        data = bytearray(pack(">H", stop))
        for op, end, code, arg, literal in self.code:
            data.extend(
                pack(">4H", op, 2 + 8 * end, code, arg + stop if literal else arg)
            )
        return bytes(data + self.pool), self.rows


def lower(raw):
    expect(type(raw) is bytes, "schema-size")
    schema = Schema(raw, diagnostics=True)
    # Check every definition, including those unreachable from the root.
    for path, node in schema.nodes.items():
        if isinstance(node, dict):
            for key in sorted(node.keys() - KEYWORDS):
                expect(False, "runtime-keyword", pointer(path, key))
    expect(schema.recursive_site is None, "runtime-cycle", schema.recursive_site or "")
    plan = Plan(schema)
    plan.visit("")
    return plan.finish()


def bind(schema, data, rows, engine, sources):
    report = dict(
        protocol="semaprax.schema.v6",
        schema=digest(schema),
        source=digest(data),
        integer=sources["exact.spx"],
        errors=rows,
        support={
            "engine": engine,
            **{k: v for k, v in sources.items() if k != "exact.spx"},
        },
    )
    return dict(**report, binding=digest(encode(report)))
