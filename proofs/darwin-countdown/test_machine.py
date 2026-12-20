"""Semantic mutations of a linked fixture; mutated code is never executed."""

import os
from pathlib import Path
import unittest

from macho import parse
import machine


class WordOverride:
    def __init__(self, image, address, original, replacement):
        self.image = image
        self.address = address
        if image.word(address) != original:
            raise AssertionError("fixture instruction changed at %#x" % address)
        self.replacement = replacement

    def word(self, pc):
        return self.replacement if pc == self.address else self.image.word(pc)

    def __getattr__(self, name):
        return getattr(self.image, name)


@unittest.skipUnless(
    os.environ.get("SPX_MACHO"), "set SPX_MACHO to linked countdown executable"
)
class MachineTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.image = parse(Path(os.environ["SPX_MACHO"]).read_bytes())
        cls.helper = cls.image.symbols["_spx_decl_6c69622e646f776e"]
        cls.main = cls.image.symbols["_main"]

    def test_baseline_and_argument_binding(self):
        self.assertIsInstance(machine.verify(self.image, 3), dict)
        for argument in (0, 4, -1):
            with self.subTest(argument=argument), self.assertRaises(ValueError):
                machine.verify(self.image, argument)

    def test_reject_semantic_instruction_mutations(self):
        # Offsets are relative to symbol starts in the linked fixture. Each
        # altered instruction remains data read by the verifier, never run.
        cases = [
            # Restore the wrong stack amount on every helper return.
            ("helper stack restoration", self.helper, 0x9C, 0x911083FF, 0x911043FF),
            # Trigger the depth failure at three instead of 256 frames.
            ("depth threshold", self.helper, 0x34, 0x7104011F, 0x71000D1F),
            # Reverse the lower-than branch after the depth comparison.
            ("depth branch", self.helper, 0x38, 0x540003E3, 0x540003E2),
            # Recurse with x-2 instead of x-1.
            ("recursive decrement", self.helper, 0xC8, 0xD1000421, 0xD1000821),
            # Send the recursive BL to its next instruction.
            ("recursive target", self.helper, 0xD8, 0x97FFFFCA, 0x94000001),
            # A successful base case must return status zero.
            ("status clobber", self.helper, 0x194, 0x52800000, 0x52800020),
            # On the success path, redirect the result store to a different slot.
            ("result store", self.helper, 0x80, 0xF9000275, 0xF9000675),
            # Compare the stack canary with the context pointer instead of saved canary.
            ("canary compare", self.helper, 0x94, 0xEB08013F, 0xEB14013F),
            ("canary tautology", self.helper, 0x94, 0xEB08013F, 0xEB09013F),
            ("saved register pair", self.helper, 0xA4, 0xA9424FF4, 0xA9414FF4),
            ("depth increment", self.helper, 0xB4, 0x11000508, 0x11000908),
            ("negative branch", self.helper, 0xBC, 0xB7F80401, 0xB6F80401),
            ("push target", self.helper, 0x6C, 0x940000AF, 0x940000AE),
            ("printf import", self.image.stubs["_printf"], 8, 0xD61F0200, 0xD61F0220),
            # Reverse the reached result==0 guard after recursive return.
            ("postcondition guard", self.helper, 0xE4, 0xB4000655, 0xB5000655),
            # Wrapper must call the helper with the requested argument.
            ("main argument", self.main, 0x70, 0x52800061, 0x52800081),
            # A different format address does not establish the output claim.
            ("printf format", self.main, 0x19C, 0x913A4000, 0x913A4400),
            # Success exit status must be zero.
            ("main status", self.main, 0x1A4, 0x52800000, 0x52800020),
        ]
        for name, base, offset, old, new in cases:
            with self.subTest(mutation=name):
                altered = WordOverride(self.image, base + offset, old, new)
                with self.assertRaises(ValueError):
                    machine.verify(altered, 3)

    def test_constant_and_missing_import(self):
        from dataclasses import replace
        from struct import pack

        field = pack("<IIII", 1, 5, 1, 0)
        altered = self.image._raw.replace(field, pack("<IIII", 1, 2, 1, 0))
        self.assertNotEqual(altered, self.image._raw)
        with self.assertRaisesRegex(ValueError, "depth status"):
            machine.verify(replace(self.image, _raw=altered), 3)
        with self.assertRaisesRegex(ValueError, "missing import"):
            machine.verify(replace(self.image, stubs={}), 3)

    @unittest.skipUnless(
        os.environ.get("SPX_EXHAUSTED"), "set SPX_EXHAUSTED to down(255)"
    )
    def test_exhausted(self):
        image = parse(Path(os.environ["SPX_EXHAUSTED"]).read_bytes())
        self.assertEqual(machine.verify(image, 255)["exit"], 73)
        for offset, old, new in [
            (0x24C, 0x52802008, 0x52802028),
            (0x2B8, 0x52800920, 0x52800000),
        ]:
            with self.assertRaises(ValueError):
                machine.verify(WordOverride(image, image.entry + offset, old, new), 255)
