"""Independent executable expectations for SEMAPRAX checked integer boundaries."""

from dataclasses import dataclass
from math import gcd, isqrt

MIN = -(1 << 63)
MAX = (1 << 63) - 1
UMAX = (1 << 64) - 1
CONVERT = "semaprax.convert.v1|1"
REQUIRES = "semaprax.contract.v1|1"


def arithmetic(code):
    return f"semaprax.arithmetic.v1|{code}"


def as_i64(value):
    return f"ok|{value}" if MIN <= value <= MAX else CONVERT


def bounded(value, code):
    return as_i64(value) if 0 <= value <= UMAX else arithmetic(code)


def trunc_rem(x, y, bits):
    if y == 0:
        return arithmetic(6)
    if x == -(1 << (bits - 1)) and y == -1:
        return arithmetic(7)
    magnitude = abs(x) % abs(y)
    return as_i64(-magnitude if x < 0 else magnitude)


@dataclass(frozen=True)
class Case:
    key: str
    expression: str
    expected: str

    @property
    def stable(self):
        return "numeric." + self.key

    def render(self):
        return f'@id("{self.stable}") fn sample_{self.key}() -> i64 {{ {self.expression} }}'


def widths():
    for index, n in enumerate((0, 1, MAX - 1, MAX, MAX + 1, MAX + 2, UMAX - 1, UMAX)):
        yield Case(f"size_{index}", f"i64_from_usize({n}usize)", as_i64(n))
    pairs = [
        ("plus_exact", UMAX - 1, "+", 1),
        ("plus_over", UMAX, "+", 1),
        ("minus_under", 0, "-", 1),
        ("minus_exact", UMAX, "-", MAX + 1),
        ("mul_zero", UMAX, "*", 0),
        ("zero_mul", 0, "*", UMAX),
        ("mul_over", 1 << 32, "*", 1 << 32),
        ("div_top", UMAX, "/", 2),
        ("div_zero", UMAX, "/", 0),
        ("rem_top", UMAX, "%", MAX + 1),
        ("rem_zero", UMAX, "%", 0),
    ]
    for key, x, op, y in pairs:
        expected = {
            "+": lambda: bounded(x + y, 1),
            "-": lambda: bounded(x - y, 2),
            "*": lambda: bounded(x * y, 3),
            "/": lambda: bounded(x // y, 5) if y else arithmetic(4),
            "%": lambda: as_i64(x % y) if y else arithmetic(6),
        }[op]()
        yield Case(key, f"i64_from_usize({x}usize {op} {y}usize)", expected)
    for index, n in enumerate((-1, 0, 255, 256, MAX)):
        yield Case(
            f"byte_{index}",
            f"i64_from_u8(u8_from_i64({n}))",
            as_i64(n) if 0 <= n < 256 else CONVERT,
        )
    for index, n in enumerate((-1, 0, MAX)):
        yield Case(
            f"signed_{index}",
            f"i64_from_usize(usize_from_i64({n}))",
            as_i64(n) if n >= 0 else CONVERT,
        )
    yield Case(
        "order_top", f"if {UMAX}usize > {MAX}usize {{ 1 }} else {{ 0 }}", as_i64(1)
    )


def evaluation():
    for bits in (32, 64):
        lo = -(1 << (bits - 1))
        for index, (x, y) in enumerate(
            ((lo, -1), (lo, 0), (lo, 3), (-7, 3), (7, -3), (-7, -3), (lo + 1, lo))
        ):
            expr = f"i64_from_i32({x}i32 % {y}i32)" if bits == 32 else f"{x} % {y}"
            yield Case(f"rem{bits}_{index}", expr, trunc_rem(x, y, bits))
    conv = "i64_from_u8(u8_from_i64(256))"
    zero = "(1 % 0)"
    for index, (left, right, expected) in enumerate(
        ((conv, zero, CONVERT), (zero, conv, arithmetic(6)))
    ):
        yield Case(f"binary_{index}", f"{left} + {right}", expected)
        yield Case(f"args_{index}", f"choose({left}, {right})", expected)
        for label, op, skipped in (("or", "||", True), ("and", "&&", False)):
            for first in (True, False):
                condition = str(first).lower()
                expr = f"if {condition} {op} {left} == 0 {{ 1 }} else {{ 0 }}"
                yield Case(
                    f"{label}_{condition}_{index}",
                    expr,
                    as_i64(int(first)) if first == skipped else expected,
                )


def library():
    # Invoke std.num directly. The mathematical oracle does not call SEMAPRAX.
    for key, expr, n in [
        ("minimum", "i64_min()", MIN),
        ("maximum", "i64_max()", MAX),
        ("sign", f"sign({MIN})", -1),
        ("sign_zero", "sign(0)", 0),
        ("absolute", f"abs({MIN + 1})", abs(MIN + 1)),
        ("even", f"if is_even({MIN}) {{ 1 }} else {{ 0 }}", int(MIN % 2 == 0)),
        ("odd", "if is_odd(-3) { 1 } else { 0 }", int(-3 % 2 != 0)),
        ("gcd", f"gcd({MAX}, 21)", gcd(MAX, 21)),
        ("power", "pow(-2, 63)", (-2) ** 63),
        ("power_zero", "pow(0, 0)", 0**0),
        ("digits", f"digit_count({MIN})", len(str(abs(MIN)))),
        ("two", f"if is_power_of_two({1 << 62}) {{ 1 }} else {{ 0 }}", 1),
        ("log2", f"log2_floor({MAX})", MAX.bit_length() - 1),
        ("log10", f"log10_floor({MAX})", len(str(MAX)) - 1),
    ]:
        yield Case("std_" + key, expr, as_i64(n))
    for index, n in enumerate((0, isqrt(MAX) ** 2 - 1, isqrt(MAX) ** 2, MAX)):
        yield Case(f"std_root_{index}", f"isqrt({n})", as_i64(isqrt(n)))
    for index, (x, y) in enumerate(((-7, 3), (-7, -3), (MIN, 3), (-1, MIN))):
        remainder = x % abs(y)
        yield Case(
            f"std_quotient_{index}",
            f"div_euclid({x}, {y})",
            as_i64((x - remainder) // y),
        )
        yield Case(f"std_remainder_{index}", f"rem_euclid({x}, {y})", as_i64(remainder))
    for index, expr in enumerate(
        (f"abs({MIN})", "isqrt(-1)", "log2_floor(0)", f"rem_euclid({MIN}, -1)")
    ):
        yield Case(f"std_requires_{index}", expr, REQUIRES)
    yield Case("std_power_over", "pow(2, 63)", arithmetic(3))


def modules(std):
    for name, prefix, rows in [
        ("widths", "module test.widths;", list(widths())),
        (
            "evaluation",
            'module test.evaluation;\n@id("numeric.choose") fn choose(a: i64, b: i64) -> i64 { a + b }',
            list(evaluation()),
        ),
        ("library", std, list(library())),
    ]:
        body = "\n".join(row.render() for row in rows)
        main = f'@id("app.main") fn main() -> i64 {{ sample_{rows[0].key}() }}'
        yield name, rows, f"{prefix}\n{body}\n{main}\n".encode()
