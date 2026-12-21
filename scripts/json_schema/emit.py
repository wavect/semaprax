"""Lower admitted schemas to closed SEMAPRAX expressions. Never splice user strings."""

from admission import FAMILIES, EXTRA_OBJECT, GROUPS, expect, pointer
from objects import emit_object
from diagnostic_flow import Flow
from table import STANDARD

TAGS = {
    "object": "tag == 1",
    "array": "tag == 2",
    "string": "tag == 3",
    "number": "tag == 4",
    "integer": "tag == 4",
    "boolean": "tag == 5 || tag == 6",
    "null": "tag == 7",
}
LIMIT = 128 * 1024


def constant(n):
    return "(-9223372036854775807 - 1)" if n == -(1 << 63) else str(n)


class Generator(Flow):
    def __init__(self, schema):
        self.schema = schema
        self.diagnostics = schema.diagnostics
        self.names = {path: f"rule{i}" for i, path in enumerate(schema.nodes)}
        self.rows = [row.copy() for row in STANDARD]
        self.imports = {}
        self.shared = {}
        self.thresholds = False
        self.length = False
        self.literals = {}
        self.constants = {}
        self.originals = {}
        self.pattern_names = {
            text: f"pattern{i}" for i, text in enumerate(sorted(schema.patterns))
        }
        self.limit = 512 * 1024 if schema.extended else LIMIT

    def literal(self, key, pos):
        self.use("key_eq")
        name = self.literals.setdefault(key, f"literal{len(self.literals)}")
        return f"{name}(input, {pos})"

    def alias(self, alias, module, original):
        self.originals[alias] = original
        return self.use(alias, module)

    def pattern(self, text, pos):
        return f"{self.pattern_names[text]}(input, {pos})"

    def use(self, name, module="std.data.json.scan"):
        self.imports[name] = module
        return name

    def error(self, keyword, path, position="pos"):
        self.rows.append([keyword, path])
        if self.diagnostics:
            return f"record_failure(err, {len(self.rows) - 1}, {position})"
        return len(self.rows) - 1

    def call(self, path, arg="pos"):
        if self.diagnostics:
            return f"{self.names[path]}(input, {arg}, err)"
        if path in self.shared:
            target, first, stop, delta = self.shared[path]
            call = f"{self.names[target]}(input, {arg})"
            return f"rebase({call}, {first}, {stop}, {delta})" if first < stop else call
        return f"{self.names[path]}(input, {arg})"

    def count(self, node, path, suffix):
        for prefix, op in (("min", "<"), ("max", ">")):
            key = prefix + suffix
            if key in node:
                yield self.assign(
                    f"size {op} {node[key]}usize", self.error(key, pointer(path, key))
                )

    def object(self, node, path):
        yield from emit_object(self, node, path)

    def array(self, node, path):
        from arrays import emit_array

        yield from emit_array(self, node, path)

    def equality(self, value, name):
        if value is None:
            return "kind(input, pos) == 7"
        if type(value) is bool:
            return f"kind(input, pos) == {5 if value else 6}"
        if type(value) is str:
            if self.schema.extended:
                return f"tag == 3 && {self.literal(value, 'pos')}"
            self.use("key_eq")
            return f"kind(input, pos) == 3 && key_eq(input, pos, {name})"
        self.use("fits", "json.exact")
        self.use("read", "json.exact")
        self.use("decimal_end")
        end = "decimal_end(input, pos)"
        return f"kind(input, pos) == 4 && fits(input, pos, {end}) && read(input, pos, {end}) == {constant(value)}"

    def integer(self, node, path):
        self.use("fits", "json.exact")
        yield f"let stop = {self.use('decimal_end')}(input, pos);"
        yield self.assign(
            "!fits(input, pos, stop)", self.error("integer", pointer(path, "type"))
        )
        checks = [
            (k, op)
            for k, op in (
                ("minimum", "<"),
                ("exclusiveMinimum", "<="),
                ("maximum", ">"),
                ("exclusiveMaximum", ">="),
                ("multipleOf", "%"),
            )
            if k in node
        ]
        if checks:
            self.use("read", "json.exact")
            yield "let number = if err == 0 { read(input, pos, stop) } else { 0 };"
            for k, op in checks:
                test = f"number {op} {constant(node[k])}" + (
                    " != 0" if op == "%" else ""
                )
                yield self.assign(test, self.error(k, pointer(path, k)))

    def scalar_count(self):
        # On validated strings, count escaped scalars and UTF-8 lead bytes.
        self.use("token_end", "std.data.json.query")
        yield f"let stop = {self.use('value_end')}(input, pos, 32usize) - 1usize;"
        yield "let mut size = 0usize;"
        yield "let mut cursor = pos + 1usize;"
        yield "while cursor < stop {"
        yield "let lead = match byte_get(input, cursor) { Option::Some { value: byte } => byte < 128u8 || byte >= 192u8, Option::None {} => false, };"
        yield "size = if lead { size + 1usize } else { size };"
        yield "cursor = token_end(input, cursor);"
        yield "cursor < stop\n}"

    def string(self, node, path):
        if self.schema.extended:
            self.length = True
            yield "let size = scalar_count(input, pos);"
        else:
            yield from self.scalar_count()
        yield from self.count(node, path, "Length")

    def extended_body(self, node, path):
        if path in self.schema.refs:
            yield f"let target = {self.call(self.schema.refs[path])};"
            if self.diagnostics:
                yield "if target > 0 { return target; }"
                yield "err = target;"
            else:
                yield "if target != 0 { return target; }"
        types = node.get("type", [])
        if isinstance(types, str):
            types = [types]
        yield f"let tag = {self.use('kind')}(input, pos);"
        if types:
            tests = [TAGS[t] for t in types]
            code = self.error("type", pointer(path, "type"))
            mismatch = f"!({' || '.join(tests)})"
            if self.diagnostics:
                # Later ordinals can still have independent failures such as
                # const. Family-specific operations below guard the actual tag.
                yield self.assign(mismatch, code)
            else:
                yield f"if {mismatch} {{ return {code}; }}"
        for family in ("object", "array", "string", "integer"):
            if family == "integer":
                if self.schema.structural:
                    from structural import numeric

                    yield from numeric(self, node, path, types)
                    continue
                if "integer" not in types or "number" in types:
                    for key, op in (
                        ("minimum", "<"),
                        ("maximum", ">"),
                        ("exclusiveMinimum", "<="),
                        ("exclusiveMaximum", ">="),
                    ):
                        if key in node:
                            self.thresholds = True
                            test = f"tag == 4 && compare_number(input, pos, {constant(node[key])}) {op} 0"
                            yield self.assign(test, self.error(key, pointer(path, key)))
                    continue
            elif not any(k in node for k in FAMILIES[family]) and not (
                family == "object" and EXTRA_OBJECT.intersection(node)
            ):
                continue
            if types == [family] and not self.schema.annotations:
                yield from getattr(self, family)(node, path)
                continue
            yield f"err = if {self.active} && {TAGS[family]} {{"
            yield from getattr(self, family)(node, path)
            yield "err } else { err };"
        if node.get("uniqueItems") is True:
            self.use("unique", "json.equality")
            yield self.assign(
                "tag == 2 && !unique(input, pos)",
                self.error("uniqueItems", pointer(path, "uniqueItems")),
            )
        if "pattern" in node:
            matches = self.pattern(node["pattern"], "pos")
            yield self.assign(
                f"tag == 3 && !{matches}",
                self.error("pattern", pointer(path, "pattern")),
            )

    def body(self, node, path):
        if type(node) is bool:
            if self.diagnostics:
                yield "let err = skip;"
                yield "err" if node else self.error("false", path)
            else:
                yield "0" if node else str(self.error("false", path))
            return
        if "$ref" in node and not self.schema.extended:
            yield self.call(self.schema.refs[path])
            return
        if (
            self.schema.extended
            and not self.diagnostics
            and set(node) == {"type"}
            and isinstance(node["type"], str)
            and node["type"] != "integer"
        ):
            yield f"let tag = {self.use('kind')}(input, pos);"
            code = self.error("type", pointer(path, "type"))
            yield f"if {TAGS[node['type']]} {{ 0 }} else {{ {code} }}"
            return
        yield "let mut err = skip;" if self.diagnostics else "let mut err = 0;"
        if self.schema.extended:
            yield from self.extended_body(node, path)
        elif "type" in node:
            kind = node["type"]
            yield f"let tag = {self.use('kind')}(input, pos);"
            yield self.assign(
                f"!({TAGS[kind]})", self.error("type", pointer(path, "type"))
            )
            if kind in ("integer", "object", "array", "string") and (
                kind == "integer"
                or set(node).difference(("type", "$defs", "$schema", "not", *GROUPS))
            ):
                yield "err = if err == 0 {"
                yield from getattr(self, kind)(node, path)
                yield "err } else { err };"
        for keyword in ("const", "enum"):
            if keyword not in node:
                continue
            self.use("kind")
            values = node[keyword] if keyword == "enum" else [node[keyword]]
            terms = []
            for i, value in enumerate(values):
                if self.schema.structural:
                    from structural import comparison

                    terms.append(comparison(self, value))
                    continue
                name = f"value_{keyword}{i}"
                if type(value) is str and not self.schema.extended:
                    literal = ", ".join(f"{n}u8" for n in value.encode()) or "0u8; 0"
                    yield f"let raw_{name} = [{literal}];"
                    yield f"let {name} = array_as_slice(raw_{name});"
                terms.append(f"({self.equality(value, name)})")
            matches = " || ".join(terms) or "false"
            yield self.assign(
                f"!({matches})", self.error(keyword, pointer(path, keyword))
            )
        if "if" in node:
            empty = "err" if self.diagnostics else "0"
            yes = self.call(pointer(path, "then")) if "then" in node else empty
            no = self.call(pointer(path, "else")) if "else" in node else empty
            test = self.predicate(pointer(path, "if"))
            if self.schema.annotations:
                yield f"let condition = {self.active} && {test} == 0;"
                yield self.assign("true", f"if condition {{ {yes} }} else {{ {no} }}")
            else:
                yield self.assign("true", f"if {test} == 0 {{ {yes} }} else {{ {no} }}")
        for group in GROUPS:
            if group not in node:
                continue
            base = pointer(path, group)
            evaluate = self.call if group == "allOf" else self.predicate
            calls = [evaluate(pointer(base, i)) for i in range(len(node[group]))]
            if ("unevaluatedProperties" in node or "unevaluatedItems" in node) and not (
                self.diagnostics and group == "allOf"
            ):
                # Coverage needs the full set of successful branches, even for
                # anyOf. Cache each result once for both assertion and coverage.
                for i, call in enumerate(calls):
                    result = f"result_{group}{i}"
                    yield f"let {result} = if {self.active} {{ {call} }} else {{ err }};"
                    calls[i] = result
            if group == "allOf":
                for call in calls:
                    yield self.assign("true", call)
            else:
                code = self.error(group, base)
                if group == "anyOf":
                    yield self.assign(" && ".join(c + " != 0" for c in calls), code)
                else:
                    total = " + ".join(
                        f"(if {c} == 0 {{ 1 }} else {{ 0 }})" for c in calls
                    )
                    yield self.assign(f"{total} != 1", code)
        if "not" in node:
            yield self.assign(
                self.predicate(pointer(path, "not")) + " == 0",
                self.error("not", pointer(path, "not")),
            )
        if self.schema.annotations:
            from annotations_v4 import emit_annotations

            yield from emit_annotations(self, node, path)
        elif "unevaluatedProperties" in node:
            from evaluated import emit_coverage

            yield from emit_coverage(self, node, path)
        yield "err"

    def source(self):
        self.use("root")
        self.use("strict_end")
        blocks = []
        if self.diagnostics:
            from diagnostic_flow import RECORD

            blocks.append(RECORD)
        planned = None
        if (
            self.schema.extended
            and not self.diagnostics
            and not self.schema.bundled
            and not self.schema.recursive_site
            and len(self.schema.nodes) > 64
        ):
            from sharing import plan, REBASE

            self.shared, planned = plan(Generator(self.schema))
            if self.shared:
                blocks.append(REBASE)
        for path, node in self.schema.nodes.items():
            if path == self.schema.recursive_site:
                # Direct child calls are specialized below.
                continue
            name = self.names[path]
            body = "\n".join(self.body(node, path))
            if path in self.shared:
                continue
            if not path and self.schema.recursive_site:
                from annotations_v4 import bounded_descent

                blocks.extend(
                    bounded_descent(
                        body, self.names[self.schema.recursive_site], self.parameter
                    )
                )
                continue
            blocks.append(
                f'@id("schema.generated.{name}")\nfn {name}(input: borrow Slice<u8>, pos: usize{self.parameter}) -> i64\n{{\n{body}\n}}'
            )
        expect(planned is None or planned == self.rows, "diagnostic-layout")
        for key, name in self.literals.items():
            literal = ", ".join(f"{n}u8" for n in key.encode()) or "0u8; 0"
            blocks.append(f"""@id("schema.generated.{name}")
fn {name}(input: borrow Slice<u8>, pos: usize) -> bool
{{
    let raw = [{literal}];
    let view = array_as_slice(raw);
    key_eq(input, pos, view)
}}""")
        if self.length:
            loop = "\n".join(self.scalar_count())
            blocks.append(f"""@id("schema.generated.scalar_count")
fn scalar_count(input: borrow Slice<u8>, pos: usize) -> usize
{{
{loop}
size
}}""")
        if self.thresholds:
            from thresholds import emit_thresholds

            blocks.extend(emit_thresholds(self))
        if self.pattern_names:
            from patterns import emit_pattern

            for text, name in self.pattern_names.items():
                blocks.extend(emit_pattern(self.schema.patterns[text], name, self))
                expect(sum(map(len, blocks)) <= self.limit, "output-limit")
        if self.schema.structural:
            from structural import blocks as constant_blocks

            blocks.extend(constant_blocks(self))
            self.use("within_domain", "json.decimal")
        imports = [
            f'use function @id("{mod}.{self.originals.get(name, name)}") from {mod} as {name};'
            for name, mod in sorted(self.imports.items())
        ]
        call = "rule0(input, root(input))"
        if self.schema.structural:
            call = "if within_domain(input) { " + call + " } else { 2 }"
        from diagnostic_flow import API

        blocks.append(
            API
            if self.diagnostics
            else """@id("schema.generated.validate")
fn validate(input: borrow Slice<u8>) -> i64
{
    if byte_len(input) > 4096usize { 2 } else { if strict_end(input, 32usize, 1) != byte_len(input) { 1 } else { """
            + call
            + """ } }
}"""
        )
        source = (
            "module schema.generated;\n"
            + "\n".join(imports)
            + "\n\n"
            + "\n\n".join(blocks)
            + "\n"
        ).encode()
        expect(len(source) <= self.limit, "output-limit")
        return source
