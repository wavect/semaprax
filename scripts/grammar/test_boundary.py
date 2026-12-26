"""Generation and saved-source replay share exact entry boundaries (#3100)."""

import unittest

from boundary import candidate, main_end


class Boundary(unittest.TestCase):
    def assert_closed(self, program):
        for suffix in ("", " fn extra() {}", "\r\n[end of text]\n", ' "unfinished'):
            with self.subTest(program=program, suffix=suffix):
                raw = program + suffix
                self.assertEqual(main_end(raw), len(program))
                self.assertEqual(candidate(raw), (program, True))
                self.assertEqual(candidate(candidate(raw)[0]), (program, True))

    def test_preserve_prefix_and_inline_attributes(self):
        self.assert_closed(
            ' \r\n// λ\r\nmodule app; @id("app.main") pub fn main() -> i64 { 0 }'
        )
        self.assert_closed("fn helper() {} fn // comment\nmain\u2003() {}")
        self.assert_closed("fn main<T: Printable>(input: T) { println(input); }")

    def test_only_top_level_entries(self):
        for other in (
            "class Demo {\nfn main() {}\n}",
            'impl "a" for "b" { fn main() {} }',
            "protocol Demo { fn main() -> i64; }",
            'const MESSAGE: string = "line\nfn main() {}\n";',
            "// fn main() {}\nfn main_extra() {}",
            "fn helper() { let f = fn() { 1 }; }",
        ):
            with self.subTest(other=other):
                self.assertEqual(candidate(other), (other, False))
                self.assert_closed(other + " fn main() {}")

    def test_effects_contracts_and_nested_body(self):
        signature = "fn main() -> i64 uses // brace }\n { process.stdout.write }"
        self.assertEqual(candidate(signature), (signature, False))
        self.assert_closed(signature + " requires true ensures result == 0 { 0 }")
        self.assert_closed("fn main() -> i64 requires if true { true } else { false } { 0 }")
        self.assert_closed("fn main() -> i64 ensures match result { _ => true } { 1 }")
        self.assert_closed("fn main() { if true { println(\"}\"); } // }\n}")

    def test_expression_body_needs_outer_semicolon(self):
        expression = "fn main() -> i64 = if true { let x = 1; x } else { 0 }"
        self.assertEqual(candidate(expression), (expression, False))
        self.assert_closed(expression + ";")
        self.assert_closed('fn main() = println(";[end of text]");')
        self.assert_closed("fn main() -> i64 uses {} = [1; 4][0];")

    def test_literals_and_comments_cannot_close_a_body(self):
        self.assert_closed(r'''fn main() { println("\"}[end of text]"); let c = '}'; }''')
        self.assert_closed(r"""fn main() { let quote = '\''; let brace = '\u{7d}'; }""")
        self.assert_closed('fn main() { println("line\n}\n//"); }')
        for raw in ('fn main() { "}', "fn main() { '}", "fn main() { // }",
                    "fn main() fn other() {}", "fn main() { if true {}"):
            with self.subTest(raw=raw):
                self.assertIsNone(main_end(raw))
                self.assertEqual(candidate(raw), (raw, False))

    def test_only_terminal_transport_marker_is_removed(self):
        for raw in ("", "\r\n ", "fn main() {\n  "):
            self.assertEqual(candidate(raw + "[end of text]\r\n"), (raw, False))
        for raw in ('fn main() { "[end of text]', "// [end of text]\n",
                    "fn main() { [end of text] x", "fn main() {\r\n  "):
            self.assertEqual(candidate(raw), (raw, False))


if __name__ == "__main__":
    unittest.main()
