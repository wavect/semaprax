"""Admission and bounded reference resolution for the SEMAPRAX schema generator."""

from decimal import Decimal, InvalidOperation
import json
import re
from urllib.parse import unquote_to_bytes

EXTENDED_BYTES = 65536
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


def integral(text):
    # Compare before int() so a short exponent cannot allocate a giant integer.
    try:
        n = Decimal(text)
        if -(1 << 63) <= n < (1 << 63) and n == n.to_integral_value():
            return int(n)
    except InvalidOperation:
        pass
    raise Refusal("integer-literal-required")


def decode(raw, limit=MAX_BYTES, *, extended=False, structural=False):
    expect(0 < len(raw) <= limit, "schema-size")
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
        if structural:
            from structural import Number
        doc = json.loads(
            raw.decode("utf8"),
            object_pairs_hook=unique,
            parse_float=Number
            if structural
            else integral
            if extended
            else reject_float,
            parse_int=Number if structural else int,
            parse_constant=reject_float,
        )
        json.dumps(doc, ensure_ascii=False, default=str).encode("utf8")
        return doc
    except Refusal:
        raise
    except (ValueError, RecursionError):
        raise Refusal("invalid-json") from None


EXTRA_OBJECT = {"patternProperties", "propertyNames"}
METADATA = {
    "title": str,
    "description": str,
    "$comment": str,
    "examples": list,
    "readOnly": bool,
    "writeOnly": bool,
    "deprecated": bool,
    "default": object,
}


def local_pointer(ref, path):
    expect(
        type(ref) is str
        and ref.startswith("#")
        and not re.search(r"%(?![0-9A-Fa-f]{2})|[\x00-\x20#]", ref[1:]),
        "local-reference",
        path,
    )
    try:
        # URI fragment escaping precedes JSON Pointer interpretation. Schema
        # locations in the graph are already escaped, so compare pointers as-is.
        fragment = unquote_to_bytes(ref[1:]).decode()
    except UnicodeError:
        raise Refusal("local-reference", path) from None
    expect(
        (not fragment or fragment.startswith("/"))
        and not re.search(r"~(?![01])", fragment),
        "local-reference",
        path,
    )
    return fragment


class Schema:
    def __init__(
        self,
        raw,
        *,
        extended=False,
        structural=False,
        annotations=False,
        diagnostics=False,
        pattern_compiler=None,
    ):
        self.pattern_compiler = pattern_compiler
        self.diagnostics = diagnostics
        self.annotations = annotations = annotations or diagnostics
        self.structural = structural = structural or annotations
        self.extended = extended = extended or structural
        self.max_nodes, self.max_work, self.max_depth = (
            (384, 1024, 24) if extended else (MAX_NODES, MAX_WORK, MAX_DEPTH)
        )
        self.patterns = {}
        self.nodes = {}
        self.edges = {}
        self.refs = {}
        self.bundled = False
        self.visit(
            decode(
                raw,
                EXTENDED_BYTES if extended else MAX_BYTES,
                extended=extended,
                structural=structural,
            ),
            "",
            1,
        )
        if self.bundled:
            from resources_v4 import resolve

            resolve(self)
        elif annotations:
            for path, node in self.nodes.items():
                if isinstance(node, dict) and "$ref" in node:
                    target = local_pointer(node["$ref"], pointer(path, "$ref"))
                    self.refs[path] = target
                    self.edges[path].append(target)
        for path, target in self.refs.items():
            expect(target in self.nodes, "missing-reference", pointer(path, "$ref"))
        # A sole reference from a direct property or item can only descend
        # through strict JSON containers. No other edge can call that site.
        self.recursive_site = None
        if annotations and not self.bundled and len(self.refs) == 1:
            site, target = next(iter(self.refs.items()))
            if (
                target == ""
                and (
                    site == "/items"
                    or (site.startswith("/properties/") and site.count("/") == 2)
                )
                and self.nodes[site] == {"$ref": "#"}
            ):
                self.edges[site].remove(target)
                self.recursive_site = site
        # Check even unreachable definitions. Memoization bounds analysis of DAGs.
        self.costs = {}
        for path in self.nodes:
            self.cost(path, set())
        if annotations:
            if self.recursive_site:
                # At most 32 containers and one terminal value per descent.
                expect(33 * self.costs[""][0] <= self.max_work, "expansion", "")
            return
        from evaluated import check_reference_coverage

        for path, node in self.nodes.items():
            if isinstance(node, dict) and "unevaluatedProperties" in node:
                check_reference_coverage(self, node, path)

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
            expect(work <= self.max_work, "expansion", path)
            expect(depth <= self.max_depth, "depth", path)
        if self.annotations:
            from annotations_v4 import replay_work

            work += replay_work(self, path)
            expect(work <= self.max_work, "expansion", path)
        active.remove(path)
        self.costs[path] = (work, depth)
        return work, depth

    def pattern(self, text, path):
        from patterns import compile_pattern

        expect(type(text) is str, "pattern-type", path)
        if text not in self.patterns:
            expect(len(self.patterns) < 32, "pattern-count", path)
            compiler = (
                compile_pattern
                if self.pattern_compiler is None
                else self.pattern_compiler
            )
            self.patterns[text] = compiler(text, path)

    def visit(self, node, path, depth):
        expect(depth <= self.max_depth, "depth", path)
        expect(len(self.nodes) < self.max_nodes, "nodes", path)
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
        types = kind if self.extended and type(kind) is list else [kind]
        if "type" in node:
            expect(
                1 <= len(types) <= len(FAMILIES)
                and all(type(t) is str and t in FAMILIES for t in types)
                and len(set(types)) == len(types),
                "type",
                pointer(path, "type"),
            )
        # multipleOf still requires an explicitly integral numeric domain.
        # Other families guard their own keywords by the instance kind.
        families = ["object", "array", "string"] if self.extended else []
        if self.extended:
            families.append("integer")
        elif kind:
            families.append(kind)
        allowed = set(BASE)
        for family in families:
            allowed.update(FAMILIES[family])
        if self.extended:
            allowed.update(
                EXTRA_OBJECT
                | METADATA.keys()
                | {"$defs", "pattern", "unevaluatedProperties"}
            )
            if self.annotations:
                resources = {"$id", "$dynamicRef", "$dynamicAnchor"}
                allowed.update(resources | {"unevaluatedItems"})
                if resources.intersection(node) or (
                    type(node.get("$ref")) is str and not node["$ref"].startswith("#")
                ):
                    self.bundled = True
            if self.structural:
                allowed.add("uniqueItems")
                if "uniqueItems" in node:
                    expect(
                        type(node["uniqueItems"]) is bool,
                        "unique",
                        pointer(path, "uniqueItems"),
                    )
            elif "integer" not in types or "number" in types:
                allowed.remove("multipleOf")
            for key, shape in METADATA.items():
                if key in node:
                    expect(
                        shape is object or type(node[key]) is shape,
                        "annotation",
                        pointer(path, key),
                    )
        if path == "":
            allowed.update(("$defs", "$schema"))
            expect(node.get("$schema", DIALECT) == DIALECT, "dialect", "/$schema")
        if "$defs" in node and "$defs" in allowed:
            defs = node["$defs"]
            base = pointer(path, "$defs")
            expect(type(defs) is dict, "definitions", base)
            for key, child in sorted(defs.items()):
                loc = pointer(base, key)
                name(key, loc)
                self.visit(child, loc, depth + 1)
        for k in sorted(node):
            expect(k in allowed, "keyword", pointer(path, k))
        if "pattern" in node:
            self.pattern(node["pattern"], pointer(path, "pattern"))
        if "$ref" in node and not self.annotations:
            loc = pointer(path, "$ref")
            ref = node["$ref"]
            if self.extended:
                target = local_pointer(ref, loc)
            else:
                expect(
                    not set(node).difference(("$ref", "$defs", "$schema")),
                    "reference-siblings",
                    loc,
                )
                expect(
                    type(ref) is str
                    and re.fullmatch(r"#/\$defs/(?:[A-Za-z0-9._-]|~[01])*", ref),
                    "local-reference",
                    loc,
                )
                target = ref[1:]
            self.refs[path] = target
            self.edges[path].append(target)
            if not self.extended:
                return
        for group in GROUPS:
            if group not in node:
                continue
            children = node[group]
            loc = pointer(path, group)
            expect(type(children) is list and 1 <= len(children) <= 8, "group", loc)
            for i, child in enumerate(children):
                add(pointer(loc, i), child)
        if "if" in node and not self.annotations:
            expect("then" in node or "else" in node, "conditional", pointer(path, "if"))
        for k in ("then", "else"):
            expect(k not in node or "if" in node, "conditional", pointer(path, k))
        for keyword in ("const", "enum"):
            if keyword not in node:
                continue
            loc = pointer(path, keyword)
            values = node[keyword] if keyword == "enum" else [node[keyword]]
            if self.structural:
                from structural import check_values

                check_values(keyword, values, loc)
                continue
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
        if self.annotations:
            for key in ("unevaluatedItems", "unevaluatedProperties"):
                if key in node:
                    add(pointer(path, key), node[key])
        elif "unevaluatedProperties" in node:
            from evaluated import check_coverage

            check_coverage(node, path)
        if "object" in families:
            from objects import check_object

            check_object(node, path, add, self.pattern if self.extended else None)
        if "array" in families:
            from arrays import check_array

            check_array(node, path, add)
        for k in (k for family in families for k in FAMILIES[family]):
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
            if self.structural:
                from structural import check_bound

                check_bound(node, k, n, pointer(path, k), k in FAMILIES["integer"])
                continue
            lo, hi = (
                (-(1 << 63), (1 << 63) - 1) if k in FAMILIES["integer"] else (0, 65535)
            )
            expect(
                type(n) is int and lo <= n <= hi and (k != "multipleOf" or n > 0),
                "bound",
                pointer(path, k),
            )
