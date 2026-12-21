"""Lower admitted schemas to closed SEMAPRAX expressions. Never splice user strings."""

from admission import GROUPS, expect, pointer
from objects import assign, emit_object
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


class Generator:
    def __init__(self, schema):
        self.schema = schema
        self.names = {path: f"rule{i}" for i, path in enumerate(schema.nodes)}
        self.rows = [row.copy() for row in STANDARD]
        self.imports = {}

    def use(self, name, module="std.data.json.scan"):
        self.imports[name] = module
        return name

    def error(self, keyword, path):
        self.rows.append([keyword, path])
        return len(self.rows) - 1

    def call(self, path, arg="pos"):
        return f"{self.names[path]}(input, {arg})"

    def count(self, node, path, suffix):
        for prefix, op in (("min", "<"), ("max", ">")):
            key = prefix + suffix
            if key in node:
                yield assign(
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
        yield assign(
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
                yield assign(test, self.error(k, pointer(path, k)))

    def string(self, node, path):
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
        yield from self.count(node, path, "Length")

    def body(self, node, path):
        if type(node) is bool:
            yield "0" if node else str(self.error("false", path))
            return
        if "$ref" in node:
            yield self.call(self.schema.refs[path])
            return
        yield "let mut err = 0;"
        if "type" in node:
            kind = node["type"]
            yield f"let tag = {self.use('kind')}(input, pos);"
            yield assign(f"!({TAGS[kind]})", self.error("type", pointer(path, "type")))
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
                name = f"value_{keyword}{i}"
                if type(value) is str:
                    literal = ", ".join(f"{n}u8" for n in value.encode()) or "0u8; 0"
                    yield f"let raw_{name} = [{literal}];"
                    yield f"let {name} = array_as_slice(raw_{name});"
                terms.append(f"({self.equality(value, name)})")
            matches = " || ".join(terms)
            yield assign(f"!({matches})", self.error(keyword, pointer(path, keyword)))
        if "if" in node:
            yes = self.call(pointer(path, "then")) if "then" in node else "0"
            no = self.call(pointer(path, "else")) if "else" in node else "0"
            test = self.call(pointer(path, "if"))
            yield assign("true", f"if {test} == 0 {{ {yes} }} else {{ {no} }}")
        for group in GROUPS:
            if group not in node:
                continue
            base = pointer(path, group)
            calls = [self.call(pointer(base, i)) for i in range(len(node[group]))]
            if group == "allOf":
                for call in calls:
                    yield assign("true", call)
            else:
                code = self.error(group, base)
                if group == "anyOf":
                    yield assign(" && ".join(c + " != 0" for c in calls), code)
                else:
                    total = " + ".join(
                        f"(if {c} == 0 {{ 1 }} else {{ 0 }})" for c in calls
                    )
                    yield assign(f"{total} != 1", code)
        if "not" in node:
            yield assign(
                self.call(pointer(path, "not")) + " == 0",
                self.error("not", pointer(path, "not")),
            )
        yield "err"

    def source(self):
        self.use("root")
        self.use("strict_end")
        blocks = []
        for path, node in self.schema.nodes.items():
            name = self.names[path]
            body = "\n".join(self.body(node, path))
            blocks.append(
                f'@id("schema.generated.{name}")\nfn {name}(input: borrow Slice<u8>, pos: usize) -> i64\n{{\n{body}\n}}'
            )
        imports = [
            f'use function @id("{mod}.{name}") from {mod} as {name};'
            for name, mod in sorted(self.imports.items())
        ]
        blocks.append("""@id("schema.generated.validate")
fn validate(input: borrow Slice<u8>) -> i64
{
    if byte_len(input) > 4096usize { 2 } else { if strict_end(input, 32usize, 1) != byte_len(input) { 1 } else { rule0(input, root(input)) } }
}""")
        source = (
            "module schema.generated;\n"
            + "\n".join(imports)
            + "\n\n"
            + "\n\n".join(blocks)
            + "\n"
        ).encode()
        expect(len(source) <= LIMIT, "output-limit")
        return source
