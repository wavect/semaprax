#!/usr/bin/env python3
"""Compare the text of an `f64` with Python's `repr`, and the reading of a text with `float`.

The compiler provides `f64_shortest_text` and `string_to_f64` as SEMAPRAX source, so
every engine runs the same arithmetic. This reads those sources out of
`src/parser/text_spellings`, translates them to C, where an `i64` that
overflows stops the program as it does in SEMAPRAX, and compares the text of
each value with `repr`. A NaN is `NaN`; every other text is the one of `repr`.

Then it reads as many texts: the shortest texts of random bit patterns, which have to
give the same bits back, numbers halfway between two `f64` and just beside, long
numbers, large exponents, and texts that are no number. Each has to give the bits of
`float`, or no value where the text is not of the documented form.

`--interpreter` compares the operations that the interpreter runs in place of these
sources, `src/interpreter/provided_text/numbers.rs`, in the same way. It needs rustc.

`--margin` instead computes that no number of eighteen digits comes so near to a
number halfway between two `f64` that the digits which `f64_near_decimal` drops matter.

    check_f64_text.py [--count 1000000] [--seed 1] [--interpreter | --margin]

It needs a C compiler. It builds nothing of this repository.
"""
import argparse
import fractions
import math
import pathlib
import random
import re
import struct
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCES = ["shortest.rs", "decimals.rs", "number.rs"]
OPERATIONS = "src/interpreter/provided_text/numbers.rs"
NEEDED = ["f64_shortest_text", "f64_exact_text", "f64_limb_order", "f64_placed_text", "f64_point_text"]
NEEDED += ["string_to_f64", "f64_near_decimal", "f64_text_rounds_up", "f64_long_product"]
NUMBER = re.compile(r"-?[0-9]+(\.[0-9]+)?([eE][-+]?[0-9]+)?")
TYPES = {"i64": "int64_t", "f64": "double", "bool": "bool", "string": "text", "str": "text", "Option": "maybe"}
OPERATORS = {"+": "add", "-": "sub", "*": "mul"}
TOKEN = re.compile(
    r'\s*(?:(\d+\.\d+(?:e-?\d+)?)|(\d+)|("[^"]*")|([A-Za-z_]\w*)|(->|=>|==|!=|<=|>=|&&|\|\||[-+*/%<>=!(){};:,]))'
)

PRELUDE = r"""
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef const char *text;
static char arena[1 << 26];
static size_t used;
static char *room(size_t size) {
    if (used + size > sizeof arena) abort();
    char *at = arena + used;
    used += size;
    return at;
}
static text string_concat(text a, text b) {
    char *at = room(strlen(a) + strlen(b) + 1);
    strcpy(at, a);
    return strcat(at, b);
}
static text string_from_i64(int64_t n) {
    char *at = room(24);
    snprintf(at, 24, "%lld", (long long)n);
    return at;
}
static text string_from_str(text a) { return a; }
static int64_t string_len(text a) { return (int64_t)strlen(a); }
static bool string_starts_with(text a, text b) { return strncmp(a, b, strlen(b)) == 0; }
static int64_t string_byte_at(text a, int64_t at) {
    if (at < 0 || at >= string_len(a)) abort();
    return (unsigned char)a[at];
}
static text string_slice(text a, int64_t from, int64_t to) {
    if (from < 0 || from > to || to > string_len(a)) abort();
    char *at = room(to - from + 1);
    memcpy(at, a + from, to - from);
    at[to - from] = 0;
    return at;
}
static int64_t string_to_i64(text a, int64_t other) {
    int64_t n = 0;
    if (!*a) return other;
    for (; *a; a++)
        if (*a < '0' || *a > '9' || __builtin_mul_overflow(n, 10, &n) || __builtin_add_overflow(n, *a - '0', &n)) return other;
    return n;
}
typedef struct { bool some; double value; } maybe;
static maybe Some(double value) { return (maybe){true, value}; }
static const maybe None = {false, 0};
static double f64_from_i64(int64_t n) { return (double)n; }
static double f64_abs(double x) { return fabs(x); }
static double f64_floor(double x) { return floor(x); }
static int64_t i64_from_f64(double x) {
    if (!(x > -9223372036854775808.0 && x < 9223372036854775808.0)) abort();
    return (int64_t)x;
}
static text f64_large_text(double x, double scale) {
    (void)scale;
    return x != x ? "NaN" : x < 0 ? "-inf" : "inf";
}
#define CHECKED(name) \
    static int64_t name##_i(int64_t a, int64_t b) { \
        int64_t c; \
        if (__builtin_##name##_overflow(a, b, &c)) { fputs("overflow\n", stderr); abort(); } \
        return c; \
    }
CHECKED(add) CHECKED(sub) CHECKED(mul)
static double add_f(double a, double b) { return a + b; }
static double sub_f(double a, double b) { return a - b; }
static double mul_f(double a, double b) { return a * b; }
#define add(a, b) _Generic((a), double: add_f, default: add_i)(a, b)
#define sub(a, b) _Generic((a), double: sub_f, default: sub_i)(a, b)
#define mul(a, b) _Generic((a), double: mul_f, default: mul_i)(a, b)
"""

INTERPRETER = r"""
#![allow(dead_code)]
#[path = "NUMBERS"]
mod numbers;
use std::io::{BufRead, Read, Write};
fn main() {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::BufWriter::new(std::io::stdout().lock());
    if std::env::args().len() > 1 {
        for line in input.lines() {
            match numbers::number(&line.unwrap()) {
                Some(value) => writeln!(output, "{:016x}", value.to_bits()).unwrap(),
                None => writeln!(output, "none").unwrap(),
            }
        }
        return;
    }
    let mut bits = [0; 8];
    while input.read_exact(&mut bits).is_ok() {
        writeln!(output, "{}", numbers::shortest_text(f64::from_le_bytes(bits))).unwrap();
    }
}
"""

MAIN = r"""
int main(int count, char **arguments) {
    static char line[1 << 16];
    while (count > 1 && fgets(line, sizeof line, stdin)) {
        line[strcspn(line, "\n")] = 0;
        used = 0;
        maybe read = string_to_f64(line);
        uint64_t found;
        memcpy(&found, &read.value, sizeof found);
        if (read.some) printf("%016llx\n", (unsigned long long)found);
        else puts("none");
    }
    uint64_t bits;
    while (fread(&bits, sizeof bits, 1, stdin) == 1) {
        double value;
        memcpy(&value, &bits, sizeof value);
        used = 0;
        puts(f64_shortest_text(value));
    }
    return 0;
}
"""


class Translator:
    """The part of the language that these functions use, as C."""

    LEVELS = [["||"], ["&&"], ["==", "!=", "<", "<=", ">", ">="], ["+", "-"], ["*", "/", "%"]]

    def __init__(self, source):
        self.tokens = []
        at = 0
        source = source.rstrip()
        while at < len(source):
            match = TOKEN.match(source, at)
            if not match:
                sys.exit(f"cannot read {source[at:at + 40]!r}")
            self.tokens.append(match.group(0).strip())
            at = match.end()
        self.at = 0

    def peek(self):
        return self.tokens[self.at] if self.at < len(self.tokens) else ""

    def take(self, wanted=None):
        token = self.peek()
        if wanted is not None and token != wanted:
            sys.exit(f"expected {wanted!r}, found {token!r}")
        self.at += 1
        return token

    def function(self):
        self.take("fn")
        name = self.take()
        self.take("(")
        params = []
        while self.peek() != ")":
            param = self.take()
            self.take(":")
            params.append(f"{self.type()} {param}")
            if self.peek() == ",":
                self.take()
        self.take(")")
        self.take("->")
        head = f"static {self.type()} {name}({', '.join(params)})"
        return head, f"{head} {self.block(True)}"

    def type(self):
        name = self.take()
        if name == "borrow":
            name = self.take()
        if name == "Option":
            for part in ("<", "f64", ">"):
                self.take(part)
        return TYPES[name]

    def number_or(self):
        """`match string_to_i64(text) { Some(n) => n, None => other, }`."""
        self.take("match")
        self.take("string_to_i64")
        self.take("(")
        text = self.expression()
        for part in (")", "{", "Some", "(", "n", ")", "=>", "n", ",", "None", "=>"):
            self.take(part)
        other = self.expression()
        for part in (",", "}"):
            self.take(part)
        return f"string_to_i64({text}, {other})"

    def block(self, returns):
        """A block; `returns` when its last expression is the result."""
        self.take("{")
        lines = []
        while self.peek() != "}":
            token = self.peek()
            if token == "let":
                self.take()
                if self.peek() == "mut":
                    self.take()
                name = self.take()
                self.take("=")
                lines.append(f"__auto_type {name} = {self.expression()};")
                self.take(";")
            elif token == "while":
                self.take()
                condition = self.expression()
                lines.append(f"while ({condition}) {self.block(False)}")
            elif token == "return":
                self.take()
                lines.append(f"return {self.expression()};")
                self.take(";")
            elif token == "if":
                lines.append(self.choice(returns))
            elif self.tokens[self.at + 1] == "=":
                name = self.take()
                self.take("=")
                lines.append(f"{name} = {self.expression()};")
                self.take(";")
            else:
                lines.append(f"return {self.expression()};")
        self.take("}")
        return "{ " + "\n".join(lines) + " }"

    def choice(self, returns):
        self.take("if")
        text = f"if ({self.expression()}) {self.block(returns)}"
        if self.peek() == "else":
            self.take()
            other = self.choice(returns) if self.peek() == "if" else self.block(returns)
            text += f" else {other}"
        return text

    def value(self):
        """`if a { b } else { c }` as a value."""
        self.take("if")
        condition = self.expression()
        self.take("{")
        yes = self.expression()
        self.take("}")
        self.take("else")
        if self.peek() == "if":
            no = self.value()
        else:
            self.take("{")
            no = self.expression()
            self.take("}")
        return f"({condition} ? {yes} : {no})"

    def expression(self, level=0):
        if level == len(self.LEVELS):
            return self.atom()
        left = self.expression(level + 1)
        while self.peek() in self.LEVELS[level]:
            operator = self.take()
            right = self.expression(level + 1)
            if operator in OPERATORS:
                left = f"{OPERATORS[operator]}({left}, {right})"
            else:
                left = f"({left} {operator} {right})"
        return left

    def atom(self):
        token = self.take()
        if token == "if":
            self.at -= 1
            return self.value()
        if token == "match":
            self.at -= 1
            return self.number_or()
        if token == "!":
            return f"(!{self.atom()})"
        if token == "-":
            return f"(-{self.atom()})"
        if token == "(":
            inner = self.expression()
            self.take(")")
            return f"({inner})"
        if token[0].isdigit():
            return token if "." in token else f"INT64_C({token})"
        if token[0] == '"' or self.peek() != "(":
            return token
        self.take("(")
        arguments = []
        while self.peek() != ")":
            arguments.append(self.expression())
            if self.peek() == ",":
                self.take()
        self.take(")")
        return f"{token}({', '.join(arguments)})"


def functions():
    found = {}
    for name in SOURCES:
        source = (ROOT / "src/parser/text_spellings" / name).read_text()
        for body in re.findall(r'r#"(.*?)"#', source, re.S):
            body = re.sub(r'@id\("[^"]*"\)', "", body).strip()
            found[re.match(r"fn (\w+)", body).group(1)] = body
    return [found[name] for name in NEEDED]


def values(count, seed):
    """Random bit patterns, and as many each of the values that programs print."""
    source = random.Random(seed)
    edges = [0.0, -0.0, math.inf, -math.inf, math.nan, 5e-324, 2.0**-1022, 1.7976931348623157e308]
    edges += [2.0**power for power in range(-1074, 1024)]
    edges += [math.nextafter(edge, to) for edge in edges[8:] for to in (0.0, math.inf)]
    edges += [float(f"1e{power}") for power in range(-323, 309)]
    edges += [math.nextafter(edge, to) for edge in edges[-632:] for to in (0.0, math.inf)]
    yield from edges
    for index in range(count - len(edges)):
        kind = index % 5
        if kind == 0:
            yield struct.unpack("<d", source.getrandbits(64).to_bytes(8, "little"))[0]
        elif kind == 1:
            yield source.uniform(-1000.0, 1000.0)
        elif kind == 2:
            yield source.randrange(-(10**9), 10**9) / 10 ** source.randrange(0, 9)
        elif kind == 3:
            yield float(source.randrange(1, 10 ** source.randrange(1, 18))) * 10.0 ** source.randrange(-30, 30)
        else:
            yield source.random() * 10.0 ** source.randrange(-12, 24)


def halfway(value):
    """The digits and the power of ten of the number between `value` and the next `f64`."""
    exact = (fractions.Fraction(value) + fractions.Fraction(math.nextafter(value, math.inf))) / 2
    digits, power, twos = exact.numerator, 0, exact.denominator
    while twos > 1:
        digits, power, twos = digits * 5, power - 1, twos // 2
    return digits, power


def texts(count, seed):
    """Texts that are numbers, near ones and texts that are none."""
    source = random.Random(seed)
    yield from ["", "-", ".5", "5.", "+1", "1e", "1e+", "1.e5", "e5", "1e5.0", "1ee5", "1e5e5", "1.2.3", "--1", "1-"]
    yield from ["inf", "-inf", "nan", "NaN", "infinity", "0x10", "0x1p3", "1_000", " 1", "1 ", "1\t", "1e 5", "1,5"]
    yield from ["0", "-0", "-0.0e9", "0e999999999999999999999", "1e999999999999999999999", "-1e999999999999999999999"]
    yield from ["1e-999999999999999999999", "1E+16", "1E-5", "2.5e3", "007.50", "1e0000000000000000000000005"]
    yield from ["1" + "0" * 9999 + "e-9999", "0." + "0" * 9999 + "1e10000", "9" * 9999 + "e-9690", "9" * 9999 + "e-9691"]
    yield from [f"{digits}e{power}" for power in range(-350, 320) for digits in ("1", "9", "123456789012345678", "9" * 18, "9" * 30)]
    for value in [0.0, 5e-324, 1e-323, math.nextafter(2.0**-1022, 0), 2.0**-1022, 1.0, math.nextafter(1.0, 0), 2.0**53]:
        for digits, power in [halfway(value)]:
            yield from [f"{digits}e{power}", f"{digits - 1}e{power}", f"{digits + 1}e{power}", f"{digits}{'0' * 90}1e{power - 91}"]
    largest = 2**1024 - 2**970
    yield from [str(largest), str(largest - 1), f"{largest}.{'0' * 80}1", f"{largest - 1}.{'9' * 80}"]
    index = 0
    while True:
        index += 1
        kind = index % 8
        value = struct.unpack("<d", source.getrandbits(64).to_bytes(8, "little"))[0]
        if not math.isfinite(value):
            continue
        if kind < 3:
            yield repr(value)
        elif kind == 3:
            yield f"{value:.{source.randrange(0, 40)}{source.choice('eE')}}"
        elif kind == 4:
            yield f"{source.uniform(-1, 1) * 10.0 ** source.randrange(-20, 25):.{source.randrange(0, 60)}f}"
        elif kind == 5:
            digits = str(source.randrange(10 ** source.randrange(1, 40)))
            point = source.randrange(1, len(digits) + 1)
            whole = digits[:point] + (f".{digits[point:]}" if digits[point:] else "")
            yield whole + source.choice(["", f"e{source.randrange(-400, 400)}", f"E+{source.randrange(0, 330)}"])
        elif kind == 6 and index % 80 == 6:
            digits, power = halfway(abs(value) if abs(value) < 1.7976931348623157e308 else 1.0)
            digits = str(digits + source.randrange(-1, 2))
            if source.random() < 0.5:
                kept = source.randrange(1, len(digits) + 1)
                digits, power = digits[:kept], power + len(digits) - kept
            yield source.choice(["", "-"]) + digits + f"{'0' * 9}e{power - 9}"
        elif kind == 6:
            digits = str(source.randrange(2**53, 2**54) * 2 + 1)
            scale = source.randrange(0, 60)
            exact = str(int(digits) * 5**scale)
            yield exact + source.choice(["", "0", "1", "00000000000000000001"]) + f"e-{scale}"
        else:
            changed = list(repr(value))
            changed[source.randrange(len(changed))] = source.choice("+-.eE_x 0123456789")
            yield "".join(changed)


def margin():
    """The least distance of `digits * 10^power` to a halfway number, relative to it.

    Such a number is `odd * 2^twos` with `odd < 2^54`. For each pair of powers the
    fraction `digits / odd` would have to be near `2^twos / 10^power`, and no
    fraction is nearer to a number than its convergents.
    """
    least = 1.0
    for power in range(-345, 311):
        ten = fractions.Fraction(10) ** power
        first = max(-1075, math.floor(power * math.log2(10)) - 56)
        for twos in range(first, math.floor((power + 18) * math.log2(10)) + 2):
            wanted = fractions.Fraction(2) ** twos / ten
            top, bottom = wanted.numerator, wanted.denominator
            p0, q0, p1, q1 = 0, 1, 1, 0
            while bottom:
                part, (top, bottom) = top // bottom, (bottom, top % bottom)
                p0, q0, p1, q1 = p1, q1, part * p1 + p0, part * q1 + q0
                if q1 >= 2**54 or p1 > 10**18:
                    break
                distance = abs(q1 * wanted - p1)
                if distance:
                    most = min(2**54, 10**18 / wanted + 1)
                    least = min(least, float(distance / (most * wanted)))
    print(f"least distance 2^{math.log2(least):.1f}; the dropped digits are below 2^-148")
    sys.exit(math.log2(least) < -147)


def compare(binary, count, seed):
    given = []
    for text in texts(count, seed):
        given.append(text)
        if len(given) == count:
            break
    result = subprocess.run([binary, "read"], input="\n".join(given).encode() + b"\n", capture_output=True)
    lines = result.stdout.decode().split("\n")[:-1]
    if result.returncode or len(lines) != len(given):
        sys.exit(f"stopped after {len(lines)} texts: {result.stderr.decode()}")
    wrong = refused = 0
    for text, line in zip(given, lines):
        number = NUMBER.fullmatch(text)
        refused += not number
        wanted = struct.pack(">d", float(text)).hex() if number else "none"
        if line != wanted:
            wrong += 1
            if wrong <= 10:
                print(f"{text}: {line}, float is {wanted}")
    print(f"{len(given)} texts, {refused} of them no number, {wrong} differ from float")
    return wrong


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--count", type=int, default=1_000_000)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--margin", action="store_true")
    parser.add_argument("--interpreter", action="store_true")
    options = parser.parse_args()
    if options.margin:
        margin()
    translated = [Translator(body).function() for body in functions()]
    program = PRELUDE + "".join(f"{head};\n" for head, _ in translated)
    program += "\n".join(body for _, body in translated) + MAIN
    given = list(values(options.count, options.seed))
    with tempfile.TemporaryDirectory() as folder:
        binary = pathlib.Path(folder) / "text"
        if options.interpreter:
            source = binary.with_suffix(".rs")
            source.write_text(INTERPRETER.lstrip().replace("NUMBERS", str(ROOT / OPERATIONS)))
            compiler = ["rustc", "--edition", "2021", "-O", "-o", binary, source]
        else:
            source = binary.with_suffix(".c")
            source.write_text(program)
            compiler = ["cc", "-O1", "-w", "-ffp-contract=off", "-o", binary, source, "-lm"]
        subprocess.run(compiler, check=True)
        misread = compare(binary, options.count, options.seed)
        result = subprocess.run([binary], input=struct.pack(f"<{len(given)}d", *given), capture_output=True)
    lines = result.stdout.decode().split("\n")[:-1]
    if result.returncode or len(lines) != len(given):
        sys.exit(f"stopped after {len(lines)} values: {result.stderr.decode()}")
    wrong = 0
    for value, line in zip(given, lines):
        wanted = "NaN" if value != value else repr(value)
        if line != wanted:
            wrong += 1
            if wrong <= 10:
                print(f"{value.hex()}: {line}, repr is {wanted}")
    print(f"{len(given)} values, {wrong} differ from repr")
    sys.exit(wrong + misread != 0)


if __name__ == "__main__":
    main()
