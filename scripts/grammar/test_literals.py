"""Literal spelling parity for both readers and the optional compiler (#3105)."""

import os
from pathlib import Path
import tempfile
import unittest

import check
import gbnf_reader


def cases():
    for digits in ("0_0_7", "0xA_f", "0o3_7_7", "0b1_0_01"):
        for suffix in ("", "i32", "u32", "u8", "usize"):
            yield digits + suffix, None
    yield "4294967295u32", None
    for bad in ("1_u32", "0x1_u32", "1u32u8", "1__2", "1_", "1_u8", "0x_", "0x_f", "0xa__f",
                "0o_1", "0o7_", "0b1__0", "0b1_usize"):
        yield bad, "SPX-P003"

    for quote, code in (('"', "SPX-P005"), ("'", "SPX-P007")):
        for valid in ("0", "00", "dFF", "000000", "D7ff", "00d7FF", "e000",
                      "0E000", "FFFF", "10000", "00FFFF", "01F600", "fffff", "10FfFf"):
            yield quote + r"\u{" + valid + "}" + quote, None
        for bad in ("", "d800", "0D800", "00d800", "Dfff", "00DFFF",
                    "110000", "FFFFFF", "0000000"):
            yield quote + r"\u{" + bad + "}" + quote, code


def program(value):
    return f"fn main() -> i64 {{ let item = {value}; 0 }}\n"


class Literals(unittest.TestCase):
    def test_both_projections(self):
        rules = check.rules()
        words = set()
        for tree in rules.values():
            check.literals(tree, words)
        productions = check.plain(rules)
        gbnf = gbnf_reader.read(check.gbnf(rules))
        empty, _ = gbnf_reader.empty_and_left(gbnf)
        for value, code in cases():
            with self.subTest(value=value):
                source = program(value)
                stream, _ = check.tokens(source, words)
                accepted = stream is not None and check.recognize(productions, stream) is None
                self.assertEqual(accepted, code is None, "token grammar")
                offset = gbnf_reader.recognize(gbnf, empty, source)
                self.assertEqual(offset is None, code is None, "character grammar")

    @unittest.skipUnless(os.environ.get("SEMAPRAX_GRAMMAR_COMPILER"), "set SEMAPRAX_GRAMMAR_COMPILER")
    def test_compiler(self):
        from verdict import refusal

        compiler = os.environ["SEMAPRAX_GRAMMAR_COMPILER"]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory).resolve() / "literal.spx"
            for value, code in cases():
                with self.subTest(value=value):
                    path.write_text(program(value), encoding="utf-8")
                    self.assertEqual(
                        refusal(compiler, ["fmt", str(path), "--check", "--json"]), code
                    )


if __name__ == "__main__":
    unittest.main()
