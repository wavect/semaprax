"""Runtime DFA data preserves the existing bounded compiler's semantics."""

from bisect import bisect_right
import unittest

from letter_bounds import BOUNDS
from patterns import compile_pattern
from runtime_pattern import encode
from test_patterns import search


def decoded_search(data, subject):
    count, letters = data[2:4]
    nbound = int.from_bytes(data[4:6], "big")
    offset = 6
    rows, accepted = [], []
    for _ in range(count):
        n = int.from_bytes(data[offset : offset + 2], "big")
        accepted.append(data[offset + 2])
        offset += 3
        row = []
        for _ in range(n):
            row.append(
                (int.from_bytes(data[offset : offset + 3], "big"), data[offset + 3])
            )
            offset += 4
        rows.append(row)
    bounds = [
        int.from_bytes(data[i : i + 3], "big") for i in range(offset, len(data), 3)
    ]
    assert len(bounds) == nbound
    state = 0
    for c in subject:
        scalar = ord(c) + (
            0x110000 if letters and bisect_right(bounds, ord(c)) % 2 else 0
        )
        state = next(dst for upper, dst in rows[state] if scalar <= upper)
    return bool(accepted[state]), bounds


class RuntimePatternEncoding(unittest.TestCase):
    def test_round_trip(self):
        for pattern in ("", "^a+$", "b|😀", r"^\p{L}+$"):
            machine = compile_pattern(pattern, "/pattern")
            data = encode(machine)
            self.assertEqual(len(data), int.from_bytes(data[:2], "big"))
            self.assertEqual(data, encode(machine))
            for subject in ("", "a", "abb", "😀", "яé", "3", "\n"):
                actual, bounds = decoded_search(data, subject)
                self.assertEqual(actual, search(machine, subject), (pattern, subject))
                self.assertEqual(bounds, list(BOUNDS) if machine.letters else [])


if __name__ == "__main__":
    unittest.main()
