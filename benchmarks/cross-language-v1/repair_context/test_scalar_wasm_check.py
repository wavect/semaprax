import unittest

from production_wasm import Refusal
from scalar_wasm_check import ENTER, EXIT, statement, witness


def frame(instructions):
    n = len(instructions)
    return (
        bytes([n + 1])
        + b"\x01\x7e" * (n + 1)
        + ENTER
        + b"".join(instructions)
        + bytes([32, n, 33, 0])
        + EXIT
    )


LIT = bytes([66, 9, 33, 1])
SQUARE = bytes([32, 1, 32, 1, 16, 2, 33, 2])


class ScalarWitness(unittest.TestCase):
    def test_shared_local(self):
        blob = frame([LIT, SQUARE])
        self.assertEqual(
            witness(blob),
            [{"token": "9", "inputs": []}, {"token": "*", "inputs": [0, 0]}],
        )
        program = statement(b"#eval 123", blob)
        self.assertNotIn("#eval", program)
        self.assertIn("ProductionWasm.translated", program)

    def test_truncation_or_tail(self):
        blob = frame([LIT, SQUARE])
        for end in range(len(blob)):
            with self.subTest(end=end), self.assertRaises(Refusal):
                witness(blob[:end])
        for invalid in [blob + b"\x00", frame([]), frame([LIT] * 32)]:
            with self.assertRaises(Refusal):
                witness(invalid)
        with self.assertRaisesRegex(Refusal, "module_size"):
            statement(bytes(8193), blob)

    def test_bad_operands(self):
        for index, value, reason in [
            (1, 0, "forward_reference"),
            (3, 2, "forward_reference"),
            (5, 3, "import"),
            (7, 1, "destination"),
        ]:
            op = bytearray(SQUARE)
            op[index] = value
            with self.subTest(index=index), self.assertRaisesRegex(Refusal, reason):
                witness(frame([LIT, bytes(op)]))
