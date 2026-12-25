#!/usr/bin/env python3
"""Compare the text of an `f64` with Python's `repr` on random bit patterns.

The compiler provides `f64_shortest_text` as SEMAPRAX source, so every engine runs the
same arithmetic. This reads that source out of
`src/parser/text_spellings/shortest.rs`, translates it to C, where an `i64` that
overflows stops the program as it does in SEMAPRAX, and compares the text of
each value with `repr`. A NaN is `NaN`; every other text is the one of `repr`.

    check_f64_text.py [--count 1000000] [--seed 1]

It needs a C compiler. It builds nothing of this repository.
"""
import argparse
import math
import pathlib
import random
import re
import struct
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCES = ["shortest.rs", "decimals.rs"]
NEEDED = ["f64_shortest_text", "f64_exact_text", "f64_limb_order", "f64_placed_text", "f64_point_text"]
TYPES = {"i64": "int64_t", "f64": "double", "bool": "bool", "string": "text"}
OPERATORS = {"+": "add", "-": "sub", "*": "mul"}
TOKEN = re.compile(
    r'\s*(?:(\d+\.\d+(?:e-?\d+)?)|(\d+)|("[^"]*")|([A-Za-z_]\w*)|(->|==|!=|<=|>=|&&|\|\||[-+*/%<>=!(){};:,]))'
)

PRELUDE = r"""
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef const char *text;
static char arena[1 << 16];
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

MAIN = r"""
int main(void) {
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
            params.append(f"{TYPES[self.take()]} {param}")
            if self.peek() == ",":
                self.take()
        self.take(")")
        self.take("->")
        head = f"static {TYPES[self.take()]} {name}({', '.join(params)})"
        return head, f"{head} {self.block(True)}"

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


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--count", type=int, default=1_000_000)
    parser.add_argument("--seed", type=int, default=1)
    options = parser.parse_args()
    translated = [Translator(body).function() for body in functions()]
    program = PRELUDE + "".join(f"{head};\n" for head, _ in translated)
    program += "\n".join(body for _, body in translated) + MAIN
    given = list(values(options.count, options.seed))
    with tempfile.TemporaryDirectory() as folder:
        source = pathlib.Path(folder) / "text.c"
        source.write_text(program)
        binary = pathlib.Path(folder) / "text"
        subprocess.run(["cc", "-O1", "-w", "-ffp-contract=off", "-o", binary, source, "-lm"], check=True)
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
    sys.exit(wrong != 0)


if __name__ == "__main__":
    main()
