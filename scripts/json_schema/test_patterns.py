"""Cross-check the bounded pattern compiler on its overlap with Python re."""

from itertools import product
import re
import unittest

from admission import Refusal
from patterns import compile_pattern, emit_pattern


def search(machine, subject):
    state = 0
    for scalar in map(ord, subject):
        if machine.letters:
            from bisect import bisect_right
            from letter_bounds import BOUNDS

            scalar += 0x110000 * (bisect_right(BOUNDS, scalar) % 2)
        state = next(dst for upper, dst in machine.rows[state] if scalar <= upper)
    return state in machine.accept


class Patterns(unittest.TestCase):
    def test_reference(self):
        # No line breaks in this corpus. Python $ and dot differ on those.
        subjects = [
            "".join(chars)
            for size in range(5)
            for chars in product("ab1.😀", repeat=size)
        ] + ["ababab", "aaaab", "123", "١", "é", "a-a", "😀a😀", "😀😀😀"]
        for pattern in (
            "",
            "^$",
            "^a|b$",
            "^(a|b)$",
            "^a(b|a)*b$",
            "aab",
            "(ab|ba)+",
            "(a?|ba)*b",
            "(a|aa)+b$",
            "a{0}",
            "b{2,}",
            "^(ab){0,2}$",
            "^(?:a|ab){1,2}b?$",
            r"^\d{1,3}$",
            r"^(a|[\db])+$",
            r"[^a-z1-9]{2}$",
            r"[.a-b\-]+",
            r"\.",
            "^.😀?$",
            "^[é😀]+$",
            r"\x61\u0062",
            "^(^a|b$)$",
            "(^$|ba)",
            "^(a|)b$",
        ):
            machine = compile_pattern(pattern, "/pattern")
            reference = re.compile(pattern, re.ASCII)
            for subject in subjects:
                self.assertEqual(
                    search(machine, subject),
                    reference.search(subject) is not None,
                    (pattern, subject),
                )

    def test_scalar_semantics(self):
        for line_break in "\n\r\u2028\u2029":
            self.assertFalse(search(compile_pattern(".", ""), line_break))
            self.assertFalse(search(compile_pattern("x$", ""), "x" + line_break))
            self.assertTrue(search(compile_pattern("[^x]", ""), line_break))
        for pattern, subject in [
            (r"^\t\f\n\r\v$", "\t\f\n\r\v"),
            (r"^\[\]\(\)\{\}\^\$\*\+\?\|\.\\\/$", "[](){}^$*+?|.\\/"),
            (r"^\u0000$", "\x00"),
            ("^.$", "😀"),
            ("^.$", "\U0010ffff"),
        ]:
            self.assertTrue(search(compile_pattern(pattern, ""), subject))
        self.assertFalse(search(compile_pattern("^é$", ""), "e\u0301"))

    def test_refusals(self):
        cases = {
            "pattern-type": [None, False, [], 42],
            "pattern-syntax": [
                "\\",
                "(",
                "(a",
                ")",
                "[",
                "[]",
                "[^]",
                "[b-a]",
                "a{2,1}",
                "a{}",
                "a{,}",
                "a{2",
                "*",
                "^?",
                "$+",
                "a++",
                "a*?",
                "a{1}*",
                r"\u00g0",
                r"\x1",
            ],
            "pattern-unsupported": [
                "(?=x)",
                "(?!x)",
                "(?<=x)",
                "(?<!x)",
                "(?i)",
                r"(x)\1",
                r"\b",
                r"\p{N}",
                r"\p{Lu}",
                r"\P{L}",
                r"[\p{L}]",
                r"\s",
                r"\w",
                r"\q",
                "[[:alpha:]]",
                "[a&&b]",
                r"[\d-z]",
                r"\ud800",
            ],
            "pattern-limit": [
                "😀" * 65,
                "a" * 10000,
                "(" * 17 + ")" * 17,
                "a{33}",
                "a{999999999999999}",
                "(a{32}){32}",
                # Remembering the seventh-to-last bit exceeds the DFA cap.
                "[01]*1[01]{6}$",
            ],
        }
        for code, patterns in cases.items():
            for pattern in patterns:
                with self.subTest(pattern=str(pattern)[:32]):
                    with self.assertRaises(Refusal) as failure:
                        compile_pattern(pattern, "/properties/a~1b/pattern")
                    self.assertEqual(failure.exception.code, code)
                    self.assertEqual(failure.exception.path, "/properties/a~1b/pattern")

    def test_determinism_and_source(self):
        class Imports:
            def use(self, name, module):
                return name

            def alias(self, alias, module, original):
                return alias

        pattern = r'^"\); permit \{ clock\.read \} //😀$'
        first = compile_pattern(pattern, "")
        second = compile_pattern(pattern, "")
        self.assertEqual(first, second)
        blocks = emit_pattern(first, "pat0", Imports())
        self.assertEqual(blocks, emit_pattern(second, "pat0", Imports()))
        source = "\n".join(blocks)
        self.assertNotIn("permit", source)
        self.assertNotIn("😀", source)
        self.assertIn("fn pat0(input: borrow Slice<u8>, pos: usize) -> bool", source)

    def test_pool_order_and_paths(self):
        import json
        from admission import Schema
        from emit import Generator

        fields = {
            "z": {"pattern": "^z$"},
            "a": {"pattern": "a"},
            "zz": {"pattern": "^z$"},
        }

        def generate(properties):
            raw = json.dumps({"properties": properties}).encode()
            return Generator(Schema(raw, extended=True))

        first = generate(fields)
        source = first.source()
        self.assertEqual(source, generate(dict(reversed(fields.items()))).source())
        self.assertEqual(first.pattern_names, {"^z$": "pattern0", "a": "pattern1"})
        self.assertEqual(source.count(b"fn pattern0("), 1)
        self.assertEqual(source.count(b"fn pattern0_step("), 1)
        self.assertLess(source.index(b"fn pattern0("), source.index(b"fn pattern1("))
        self.assertEqual(source.count(b"!pattern0(input, pos)"), 2)
        for key in fields:
            self.assertIn(["pattern", f"/properties/{key}/pattern"], first.rows)

        with self.assertRaises(Refusal) as failure:
            generate({"a/b~": {"pattern": "(?=x)"}})
        self.assertEqual(failure.exception.path, "/properties/a~1b~0/pattern")
        self.assertEqual(failure.exception.code, "pattern-unsupported")

    def test_bounds(self):
        for pattern, subject in [
            ("(" * 16 + "a" + ")" * 16, "a"),
            ("^a{32}$", "a" * 32),
            ("[" + "x" * 254 + "]", "x"),
        ]:
            self.assertTrue(search(compile_pattern(pattern, ""), subject))
        # Isolate each bound on a small pattern so no larger cap masks it.
        from unittest.mock import patch

        for limit in ("MAX_NFA", "MAX_EDGES", "MAX_DFA", "MAX_TRANSITIONS"):
            with self.subTest(limit=limit), patch("patterns." + limit, 1):
                with self.assertRaises(Refusal) as failure:
                    compile_pattern("abc", "/pattern")
                self.assertEqual(failure.exception.code, "pattern-limit")
                self.assertEqual(failure.exception.path, "/pattern")

    def test_unicode_letters(self):
        machine = compile_pattern(r"^\p{L}+$", "/pattern")
        # Upper, lower, title, modifier, other, and supplementary-plane letters.
        for value in ("ABC", "éβ", "ǅ", "ʰ", "東京", "𐐀", "𠀀", "\u1c89", "A𐐀字"):
            self.assertTrue(search(machine, value), value)
        for value in (
            "",
            "a1",
            "٣",
            "𐐀!",
            "e\u0301",
            "\u0301",
            "Ⅳ",
            "😀",
            "\U0010ffff",
        ):
            self.assertFalse(search(machine, value), value)
        # Interleaved alternatives need both ordinary and property transitions.
        mixed = compile_pattern(r"^(\p{L}a|A\d|😀){1,2}$", "")
        for value in ("Aa", "A1", "😀βa", "𐐀a😀"):
            self.assertTrue(search(mixed, value), value)
        for value in ("A", "B1", "1a", "A١", "😀😀😀"):
            self.assertFalse(search(mixed, value), value)
        self.assertTrue(search(compile_pattern(r"\p{L}", ""), "1я2"))

    def test_pinned_boundaries_and_shared_classifier(self):
        import json
        import unicodedata
        from admission import Schema
        from emit import Generator
        from letter_bounds import BOUNDS
        from letters import VERSION, classifier

        self.assertEqual(VERSION, "16.0.0")
        self.assertEqual(len(BOUNDS) % 2, 0)
        self.assertEqual(sorted(set(BOUNDS)), list(BOUNDS))
        # Unpack the generated numeric cases independently, including padding.
        source = "\n".join(classifier()).split('@id("schema.generated.letter_bound")')[
            0
        ]
        words = re.findall(r"(\d+) => (\d+),", source)
        self.assertEqual([int(i) for i, _ in words], list(range(len(words))))
        unpacked = [
            (int(word) >> shift) & 0x1FFFFF
            for _, word in words
            for shift in (0, 21, 42)
        ]
        self.assertEqual(tuple(unpacked[: len(BOUNDS)]), BOUNDS)
        self.assertFalse(any(unpacked[len(BOUNDS) :]))
        if unicodedata.unidata_version == VERSION:
            # Compare the entire pinned table against the matching offline UCD.
            self.assertEqual(
                [(start, stop) for start, stop in zip(BOUNDS[::2], BOUNDS[1::2])],
                [
                    (m.start(), m.end())
                    for m in re.finditer(
                        r"L+",
                        "".join(
                            unicodedata.category(chr(scalar))[0]
                            for scalar in range(0x110000)
                        ),
                    )
                ],
            )

        obj = {"anyOf": [{"pattern": r"\p{L}"}, {"pattern": r"^\p{L}+$"}]}
        raw = json.dumps(obj).encode()
        source = Generator(Schema(raw, extended=True)).source()
        self.assertEqual(source.count(b"fn letter_symbol("), 1)
        self.assertEqual(source.count(b"letter_symbol(scalar)"), 2)
        self.assertNotIn(b"\\p{L}", source)
        plain = Generator(Schema(b'{"pattern":"a"}', extended=True)).source()
        self.assertNotIn(b"letter_symbol", plain)
