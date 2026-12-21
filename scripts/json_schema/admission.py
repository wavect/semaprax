"""Admission and bounded reference resolution for the SEMAPRAX schema generator."""

import json
import re

MAX_BYTES = 16384
MAX_NODES = 64
MAX_WORK = 128
MAX_DEPTH = 12
DIALECT = "https://json-schema.org/draft/2020-12/schema"
FAMILIES = {
    "object": (
        "properties",
        "dependentRequired",
        "dependentSchemas",
        "required",
        "additionalProperties",
        "minProperties",
        "maxProperties",
    ),
    "array": (
        "items",
        "prefixItems",
        "contains",
        "minContains",
        "maxContains",
        "minItems",
        "maxItems",
    ),
    "integer": (
        "minimum",
        "maximum",
        "exclusiveMinimum",
        "exclusiveMaximum",
        "multipleOf",
    ),
    "string": ("minLength", "maxLength"),
    "boolean": (),
    "null": (),
    "number": (),
}
GROUPS = ("allOf", "anyOf", "oneOf")
BASE = {"const", "enum", "if", "then", "else", "type", "not", "$ref", *GROUPS}


class Refusal(ValueError):
    def __init__(self, code, path=""):
        self.code, self.path = code, path
        super().__init__(code, path)


def expect(test, code, path=""):
    if not test:
        raise Refusal(code, path)


def pointer(path, key):
    return path + "/" + str(key).replace("~", "~0").replace("/", "~1")


def unique(pairs):
    doc = dict(pairs)
    expect(len(doc) == len(pairs), "duplicate-key")
    return doc


def reject_float(_):
    raise Refusal("integer-literal-required")


def decode(raw):
    expect(0 < len(raw) <= MAX_BYTES, "schema-size")
    # Bound nesting before entering a version-dependent recursive decoder.
    quoted = escaped = False
    depth = 0
    for byte in raw:
        if escaped:
            escaped = False
        elif quoted and byte == 92:
            escaped = True
        elif byte == 34:
            quoted = not quoted
        elif not quoted:
            depth += int(byte in b"{[") - int(byte in b"}]")
            expect(0 <= depth <= 64, "invalid-json")
    try:
        doc = json.loads(
            raw.decode("utf8"),
            object_pairs_hook=unique,
            parse_float=reject_float,
            parse_constant=reject_float,
        )
        json.dumps(doc, ensure_ascii=False).encode("utf8")
        return doc
    except Refusal:
        raise
    except (ValueError, RecursionError):
        raise Refusal("invalid-json") from None


class Schema:
    def __init__(self, raw):
        self.nodes = {}
        self.edges = {}
        self.refs = {}
        self.visit(decode(raw), "", 1)
        for path, target in self.refs.items():
            expect(target in self.nodes, "missing-reference", pointer(path, "$ref"))
        # Check even unreachable definitions. Memoization bounds analysis of DAGs.
        self.costs = {}
        for path in self.nodes:
            self.cost(path, set())

    def cost(self, path, active):
        if path in self.costs:
            return self.costs[path]
        expect(path not in active, "cycle", path)
        active.add(path)
        work, depth = 1, 1
        for child in self.edges[path]:
            n, d = self.cost(child, active)
            work += n
            depth = max(depth, d + 1)
            expect(work <= MAX_WORK, "expansion", path)
            expect(depth <= MAX_DEPTH, "depth", path)
        active.remove(path)
        self.costs[path] = (work, depth)
        return work, depth

    def visit(self, node, path, depth):
        expect(depth <= MAX_DEPTH, "depth", path)
        expect(len(self.nodes) < MAX_NODES, "nodes", path)
        expect(type(node) in (bool, dict), "schema", path)
        self.nodes[path] = node
        self.edges[path] = []
        if type(node) is bool:
            return

        def add(child, value):
            self.edges[path].append(child)
            self.visit(value, child, depth + 1)

        def name(key, loc):
            expect(type(key) is str and len(key.encode()) <= 64, "name", loc)

        kind = node.get("type")
        if "type" in node:
            expect(
                type(kind) is str and kind in FAMILIES, "type", pointer(path, "type")
            )
        allowed = BASE.union(FAMILIES.get(kind, ()))
        if path == "":
            allowed.update(("$defs", "$schema"))
            expect(node.get("$schema", DIALECT) == DIALECT, "dialect", "/$schema")
            defs = node.get("$defs", {})
            expect(type(defs) is dict, "definitions", "/$defs")
            for key, child in sorted(defs.items()):
                loc = pointer("/$defs", key)
                name(key, loc)
                self.visit(child, loc, depth + 1)
        for k in sorted(node):
            expect(k in allowed, "keyword", pointer(path, k))
        if "$ref" in node:
            loc = pointer(path, "$ref")
            expect(
                not set(node).difference(("$ref", "$defs", "$schema")),
                "reference-siblings",
                loc,
            )
            ref = node["$ref"]
            expect(
                type(ref) is str
                and re.fullmatch(r"#/\$defs/(?:[A-Za-z0-9._-]|~[01])*", ref),
                "local-reference",
                loc,
            )
            self.refs[path] = ref[1:]
            self.edges[path].append(ref[1:])
            return
        for group in GROUPS:
            if group not in node:
                continue
            children = node[group]
            loc = pointer(path, group)
            expect(type(children) is list and 1 <= len(children) <= 8, "group", loc)
            for i, child in enumerate(children):
                add(pointer(loc, i), child)
        if "if" in node:
            expect("then" in node or "else" in node, "conditional", pointer(path, "if"))
        for k in ("then", "else"):
            expect(k not in node or "if" in node, "conditional", pointer(path, k))
        for keyword in ("const", "enum"):
            if keyword not in node:
                continue
            loc = pointer(path, keyword)
            values = node[keyword] if keyword == "enum" else [node[keyword]]
            expect(type(values) is list and 1 <= len(values) <= 8, "values", loc)
            seen = set()
            for i, value in enumerate(values):
                site = pointer(loc, i) if keyword == "enum" else loc
                expect(
                    value is None
                    or type(value) is bool
                    or (type(value) is int and -(1 << 63) <= value < (1 << 63))
                    or (type(value) is str and len(value.encode()) <= 64),
                    "scalar",
                    site,
                )
                key = (type(value), value)
                expect(key not in seen, "repeated-value", site)
                seen.add(key)
        for k in ("not", "if", "then", "else"):
            if k in node:
                add(pointer(path, k), node[k])
        if kind == "object":
            from objects import check_object

            check_object(node, path, add)
        if kind == "array":
            from arrays import check_array

            check_array(node, path, add)
        for k in FAMILIES.get(kind, ()):
            if k not in node or k in (
                "properties",
                "required",
                "additionalProperties",
                "dependentRequired",
                "dependentSchemas",
                "prefixItems",
                "items",
                "contains",
            ):
                continue
            n = node[k]
            lo, hi = (-(1 << 63), (1 << 63) - 1) if kind == "integer" else (0, 65535)
            expect(
                type(n) is int and lo <= n <= hi and (k != "multipleOf" or n > 0),
                "bound",
                pointer(path, k),
            )
