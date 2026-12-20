import unittest
from unittest.mock import patch

import helper_finish as finish
from common import CheckedFailure


def body(name):
    value = bytearray(598)
    value[:7] = finish.PROLOGUE
    arithmetic = finish.LAYOUTS[name][1]
    value[7 : 7 + len(arithmetic)] = arithmetic
    value[340:343] = finish.LAYOUTS[name][2]
    value[343:350] = finish.CONTINUATION
    value[585:598] = finish.EPILOGUE
    return bytes(value)


class HelperFinishTests(unittest.TestCase):
    def test_exact_three_layouts_and_hostile_byte_mutations(self):
        for name in finish.LAYOUTS:
            raw = body(name)
            result = finish.check_helper(name, raw)
            self.assertEqual(result["jump_destination"], 585)
            self.assertEqual(result["return_stack_delta"], 48)
            for offset in (
                0,
                7,
                10,
                340,
                342,
                343,
                345,
                346,
                585,
                590,
                591,
                593,
                596,
                597,
            ):
                changed = bytearray(raw)
                changed[offset] ^= 1
                with (
                    self.subTest(name=name, offset=offset),
                    self.assertRaises(CheckedFailure),
                ):
                    finish.check_helper(name, bytes(changed))
            with self.assertRaises(CheckedFailure):
                finish.check_helper(name, raw[:-1])

    def test_abstract_saved_words_and_nonoverlap_assumptions(self):
        values = [10, 11, 12, 13, 14, 15]
        observed = finish.stack_control(values, 0x1000, 0x2000)
        self.assertEqual(
            observed,
            {"rbx": 11, "r14": 12, "r15": 13, "rbp": 14, "rip": 15, "rsp": 0x1030},
        )
        swapped = [10, 12, 11, 13, 14, 15]
        self.assertNotEqual(finish.stack_control(swapped, 0x1000, 0x2000), observed)
        for stack, pointer, output in (
            (values, 0x1001, 0x2000),
            (values, 0x1000, 0x1010),
            (values[:-1], 0x1000, 0x2000),
            (values, 2**47, 0x2000),
            ([True, 11, 12, 13, 14, 15], 0x1000, 0x2000),
        ):
            with self.assertRaises(CheckedFailure):
                finish.stack_control(stack, pointer, output)

    def test_extracted_input_requires_exact_pinned_bytes(self):
        data = bytes(range(256)) * 2 + bytes(range(110))
        pin = finish.sha256(data).removeprefix("sha256:")
        with patch.dict(finish.EXTRACTED, {"depth": pin}):
            self.assertEqual(finish.checked_extraction("depth", data), data)
            for bad in (data[:-1], data + b"x", bytes([data[0] ^ 1]) + data[1:]):
                with self.assertRaises(CheckedFailure):
                    finish.checked_extraction("depth", bad)
            with self.assertRaises(CheckedFailure):
                finish.checked_extraction("unknown", data)

    def test_generated_lean_uses_actual_slices(self):
        raw = body("depth")
        source = finish.source_for("depth", raw)
        self.assertIn("NativeISA.slice body 340 3", source)
        self.assertIn("HelperMemory.add_bytes", source)
        self.assertIn("theorem wrongStore", source)
        self.assertIn("import HelperJoined", source)
        for name in finish.LAYOUTS:
            generated = finish.source_for(name, body(name))
            for offset, size, _ in finish.instructions(name):
                self.assertIn(f"NativeISA.slice body {offset} {size}", generated)
                self.assertEqual(generated.count(f"#print axioms at{offset}\n"), 1)


if __name__ == "__main__":
    unittest.main()
