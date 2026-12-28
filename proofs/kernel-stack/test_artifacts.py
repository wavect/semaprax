"""Mutation controls for the raw Wasm boundaries trusted by the Lean driver."""

import hashlib
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import artifacts as a  # noqa: E402

# Compiler output, independent of the decoder constants. main calls the second
# function with (4, false) and selects 42 or 77. The helper uses !, && and ||.
MIXED = bytes.fromhex("""
0061736d01000000011a0560027e7e017e60017e017e60017f006000017e6002
7e7f017f026d0703656e76077370785f616464000003656e76077370785f7375
62000003656e76077370785f6d756c000003656e76077370785f646976000003
656e76077370785f72656d000003656e76077370785f6e6567000103656e7611
7370785f636f6e74726163745f6661696c00020304030304030606017f014100
0b0711010d73656d61707261785f6d61696e00090a8801033902017e017f2300
41016a240023004180024b044041121006000b42044100100821012001047e42
2a0542cd000b2100230041016b240020000b4302017f017f230041016a240023
004180024b044041121006000b20004200552103200145047f20030541000b04
7f41010520012003460b2102230041016b240020020b08004100240010070b
""")


class ArtifactTests(unittest.TestCase):
    def test_mixed_forward_call_and_locals(self):
        main, helper = a.decode(MIXED)
        self.assertEqual(a.main_index(MIXED), 0)
        self.assertEqual(
            main,
            dict(
                params=[],
                ret="i64",
                locals=["i64", "bool"],
                code=bytes.fromhex("42044100100821012001047e422a0542cd000b"),
                checks=b"",
            ),
        )
        self.assertEqual(
            helper,
            dict(
                params=["i64", "bool"],
                ret="bool",
                locals=["bool", "bool"],
                code=bytes.fromhex(
                    "20004200552103200145047f20030541000b047f41010520012003460b"
                ),
                checks=b"",
            ),
        )

    def test_malformed_envelopes_and_typed_bodies(self):
        for end in range(len(MIXED)):
            with self.assertRaises(ValueError):
                a.decode(MIXED[:end])
        with self.assertRaises(ValueError):
            a.decode(MIXED + b"\0")
        for before, after in (
            ("011a05", "019a0005"),  # padded section length
            ("0a88010339", "0a890103b900"),  # padded body length
            ("60027e7e", "60027e7f"),  # arithmetic signature
            ("6164640000", "6164640001"),  # import type
            ("7370785f616464", "7370785f737562"),  # name
            ("030403030403", "030403030003"),  # helper signature
            ("0606017f014100", "0606017f014101"),  # depth global
            ("6e00090a", "6e00070a"),  # export skips reset
            ("02017e017f", "02017f017f"),  # return slot
            ("4180024b", "4181024b"),  # depth limit
            ("41121006", "41111006"),  # guard code
            ("6b24002002", "6b24002001"),  # wrong result
            ("410024001007", "410124001007"),  # reset
            ("240010070b", "240010080b"),  # non-entry signature
            ("420441001008", "420441001009"),  # wrapper call
            ("420441001008", "420442001008"),  # wrong argument type
            ("420441001008", "420441021008"),  # invalid bool
            ("21012001", "21012000"),  # reserved result slot
            ("422a0542", "422a0b42"),  # missing else
            ("42cd000b", "4280000b"),  # padded signed literal
            ("2001200346", "2001200351"),  # bool compared as i64
        ):
            with self.subTest(before=before, after=after):
                old = bytes.fromhex(before)
                self.assertIn(old, MIXED)
                with self.assertRaises(ValueError):
                    a.decode(MIXED.replace(old, bytes.fromhex(after), 1))

    def test_inline_arithmetic_is_typed(self):
        # A parameter (0), the result (1) and one scratch local (2).
        def check(code):
            code = bytes.fromhex(code + "21 01")
            a.validate_code(code, bytes([a.I64]), bytes([a.I64] * 2), a.I64, [])

        check("20 00 22 02 42 01 7c 42 00 7f")
        check("20 00 50 20 00 42 01 58 71 04 7e 42 00 05 20 00 0b")
        for code in (
            "20 00 22 01",  # the result slot is reserved
            "20 00 22 00",  # a parameter is read only
            "20 00 50 22 02 1a",  # an i32 in an i64 local
            "41 01 42 01 7c",  # an i32 operand
            "20 00 42 01 58",  # a flag as the i64 result
            "20 00 20 00 71",  # i64 operands of i32.and
            "20 00 42 01 80",  # div_u is never emitted
        ):
            with self.subTest(code=code), self.assertRaises(ValueError):
                check(code)

    def test_contracts_surround_the_result(self):
        # fn f(n: i64) -> i64 requires n > 0 ensures result < n { n }
        def check(code):
            code = bytes.fromhex(code)
            return a.validate_code(code, bytes([a.I64]), bytes([a.I64]), a.I64, [])

        before = "20 00 42 00 55 45 04 40 41 01 10 06 00 0b"
        after = "20 01 20 00 53 45 04 40 41 02 10 06 00 0b"
        body = "20 00 21 01"
        self.assertEqual(check(before + body + after), (16, 18))
        self.assertEqual(check(before * 2 + body), (30, 32))
        for code in (
            after + body,  # the result before it is written
            body + before,  # the code of `requires` after the body
            before.replace("41 01", "41 02") + body,
            before.replace("41 01", "41 12") + body,
            before.replace("00 0b", "0b") + body,  # goes on after the call
            before.replace("10 06", "10 05") + body,  # another import
            before,  # no result
            body * 2,
            body + "20 00",  # a value is left
        ):
            with self.subTest(code=code), self.assertRaises(ValueError):
                check(code)

    def test_runtime_requires_exact_module_and_template(self):
        template = a.RUNTIME.read_bytes()
        runtime = a.expected_runtime(template, MIXED)
        self.assertIn(hashlib.sha256(MIXED).hexdigest().encode(), runtime)
        self.assertEqual(runtime.count(b"liveBytes += "), 1)
        with self.assertRaisesRegex(ValueError, "runtime marker"):
            a.expected_runtime(
                template.replace(b"entries.set(", b"entries.put("), MIXED
            )
        with tempfile.TemporaryDirectory(
            dir=Path(__file__).resolve().parent
        ) as scratch:
            module = Path(scratch) / "app.wasm"
            path = module.with_name("semaprax.js")
            path.write_bytes(runtime)
            self.assertEqual(a.runtime_bytes(module, MIXED), runtime)
            with self.assertRaisesRegex(ValueError, "runtime drift"):
                a.runtime_bytes(module, MIXED + b"\0")
            path.write_bytes(runtime + b" ")
            with self.assertRaisesRegex(ValueError, "runtime drift"):
                a.runtime_bytes(module, MIXED)

    def test_observation_shape(self):
        status = b'{"status":{"schema":"semaprax.status.v1","domain_id":"semaprax.arithmetic.v1","code":4}}'
        self.assertEqual(a.outcome(status)["status"]["code"], 4)
        clause = status.replace(b"arithmetic", b"contract")
        for code in (1, 2):
            row = a.outcome(clause.replace(b"4}", b"%d}" % code))
            self.assertEqual(row["status"]["code"], code)
        self.assertEqual(a.outcome(b'{"value":"-7"}'), {"value": "-7"})
        for raw in (
            b'{"value":"9223372036854775808"}',
            b'{"value":7}',
            b'{"value":"07"}',
            b'{"value":"7","value":"7"}',
            status.replace(b"4}", b"true}"),
            clause,
            clause.replace(b"4}", b"0}"),
            clause.replace(b"4}", b"18}"),
        ):
            with self.assertRaises(ValueError):
                a.outcome(raw)


if __name__ == "__main__":
    unittest.main()
