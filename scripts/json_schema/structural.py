"""Lossless schema data, structural keyword admission and checked calls for v3."""

from dataclasses import dataclass
from decimal import Decimal
import json
import re

from admission import expect, pointer


@dataclass(frozen=True)
class Number:
    raw: str

    def __post_init__(self):
        # The JSON decoder checks syntax. Bound the written exponent before
        # any Decimal operations, without int() on a hostile digit run.
        expect(len(self.raw) <= 4096, "number-size")
        parts = re.split("[Ee]", self.raw)
        if len(parts) == 2:
            digits = parts[1].lstrip("+-").lstrip("0") or "0"
            expect(len(digits) <= 5 and int(digits) <= 10000, "exponent")


def render(value):
    """Stable JSON, retaining number tokens without floating-point parsing."""
    if isinstance(value, Number):
        return value.raw
    if isinstance(value, list):
        return "[" + ",".join(render(v) for v in value) + "]"
    if isinstance(value, dict):
        return (
            "{"
            + ",".join(render(k) + ":" + render(value[k]) for k in sorted(value))
            + "}"
        )
    return json.dumps(value, ensure_ascii=False, allow_nan=False)


def value_key(value, site, depth=0):
    if isinstance(value, (dict, list)):
        expect(depth < 32, "value-depth", site)
        if isinstance(value, dict):
            return dict, tuple(
                (k, value_key(v, site, depth + 1)) for k, v in sorted(value.items())
            )
        return list, tuple(value_key(v, site, depth + 1) for v in value)
    if isinstance(value, Number):
        return Number, Decimal(value.raw)
    return type(value), value


def check_values(keyword, values, loc):
    expect(type(values) is list and len(values) <= 16, "values", loc)
    seen = set()
    for i, value in enumerate(values):
        site = pointer(loc, i) if keyword == "enum" else loc
        expect(len(render(value).encode()) <= 4096, "value-size", site)
        key = value_key(value, site)
        expect(key not in seen, "repeated-value", site)
        seen.add(key)


def divisor(n, site):
    value = Decimal(n.raw)
    expect(value > 0, "bound", site)
    _, digits, power = value.as_tuple()
    coefficient = "".join(map(str, digits))
    reduced = coefficient.rstrip("0")
    power += len(coefficient) - len(reduced)
    expect(len(reduced) <= 17 and abs(power) <= 10000, "divisor", site)
    return int(reduced), power


def check_bound(node, k, n, site, numeric):
    expect(isinstance(n, Number), "bound", site)
    if k == "multipleOf":
        divisor(n, site)
    elif not numeric:
        size = Decimal(n.raw)
        expect(0 <= size <= 65535 and size == size.to_integral_value(), "bound", site)
        node[k] = int(size)


def comparison(gen, value, numeric=False):
    data = render(value).encode()
    name = gen.constants.setdefault((numeric, data), f"constant{len(gen.constants)}")
    return f"{name}(input, pos)"


def blocks(gen):
    for (numeric, data), name in gen.constants.items():
        literal = ", ".join(f"{n}u8" for n in data)
        if numeric:
            kind = "i64"
            target = gen.use("compare", "json.decimal")
        else:
            kind = "bool"
            target = gen.use("equal", "json.equality")
        yield f"""@id("schema.generated.{name}")
fn {name}(input: borrow Slice<u8>, pos: usize) -> {kind}
{{
    let raw = [{literal}];
    let view = array_as_slice(raw);
    {target}(input, pos, view, 0usize)
}}"""


def numeric(gen, node, path, types):
    if "integer" in types and "number" not in types:
        gen.use("integral", "json.decimal")
        yield gen.assign(
            "tag == 4 && !integral(input, pos)",
            gen.error("integer", pointer(path, "type")),
        )
    for k, op in (
        ("minimum", "<"),
        ("exclusiveMinimum", "<="),
        ("maximum", ">"),
        ("exclusiveMaximum", ">="),
    ):
        if k in node:
            term = comparison(gen, node[k], True)
            yield gen.assign(
                f"tag == 4 && {term} {op} 0", gen.error(k, pointer(path, k))
            )
    if "multipleOf" in node:
        site = pointer(path, "multipleOf")
        c, p = divisor(node["multipleOf"], site)
        gen.use("multiple", "json.decimal")
        yield gen.assign(
            f"tag == 4 && !multiple(input, pos, {c}, {p})",
            gen.error("multipleOf", site),
        )
