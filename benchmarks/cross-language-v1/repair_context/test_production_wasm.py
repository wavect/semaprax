import unittest
from production_wasm import Refusal, sections, code_bodies, uleb, document


class ModuleFraming(unittest.TestCase):
    def test_strict_sections_and_bodies(self):
        module = b"\0asm\1\0\0\0\x01\x01\0\x0a\x04\x01\x02\0\x0b"
        self.assertEqual(code_bodies(sections(module)[10]), [b"\0\x0b"])
        for bad in [module[:-1], module + b"\0", module + b"\x0a\x01\0", b"\0asm\0\0\0\0"]:
            with self.subTest(bad=bad), self.assertRaises(Refusal):
                sections(bad)

    def test_generated_proof_includes_independent_machine_claim(self):
        rows = [{"token": "2", "inputs": []}]
        doc = document("", b"abc", rows, 2, b"source").decode()
        self.assertIn("ProductionWasm.machine submitted = some (2 : Int)", doc)
        self.assertIn("ProductionWasm.run [] selectedOps = some (2 : Int)", doc)
        self.assertIn("submitted = ProductionWasm.encode selectedOps", doc)
        self.assertIn("#print axioms machine_result", doc)

    def test_bounded_canonical_leb(self):
        self.assertEqual(uleb(bytes([0x80, 1]), 0), (128, 2))
        for bad in [b"", b"\x80", b"\x80\0", b"\xff\xff\xff\xff\x10"]:
            with self.subTest(bad=bad), self.assertRaises(Refusal):
                uleb(bad, 0)
        with self.assertRaises(Refusal):
            code_bodies(b"\x01\x02\0")


if __name__ == "__main__":
    unittest.main()
