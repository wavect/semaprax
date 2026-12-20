import hashlib
from pathlib import Path
import struct
import tempfile
import unittest

from inspect_elf_isa import (
    ISA_NEEDED,
    LEVELS,
    MAX_BYTES,
    PT_GNU_PROPERTY,
    Refusal,
    inspect,
    read_regular,
)


def record(bits, tag=ISA_NEEDED):
    return struct.pack("<IIII", tag, 4, bits, 0)


def fixture(properties=None, copies=1):
    count = 1 + (copies if properties is not None else 0)
    start = 64 + count * 56
    note = (
        b""
        if properties is None
        else struct.pack("<III4s", 4, len(properties), 5, b"GNU\0") + properties
    )
    size = start + len(note)
    header = struct.pack(
        "<16sHHIQQQIHHHHHH", b"\x7fELF\x02\x01\x01", 3, 62, 1, 0, 64, 0, 0, 64, 56, count, 0, 0, 0
    )
    load = struct.pack("<IIQQQQQQ", 1, 5, 0, 0, 0, size, size, 4096)
    prop = struct.pack("<IIQQQQQQ", PT_GNU_PROPERTY, 4, start, 0, 0, len(note), len(note), 8)
    return header + load + prop * (count - 1) + note


class Probe(unittest.TestCase):
    def test_combinations(self):
        for bits in range(1, 16):
            data = fixture(record(bits))
            for i, level in enumerate(LEVELS):
                status, doc = inspect(data, level)
                self.assertEqual(status, int(bits.bit_length() > i + 1))
                self.assertEqual(doc["needed"], LEVELS[bits.bit_length() - 1])
                self.assertEqual(doc["sha256"], hashlib.sha256(data).hexdigest())
                self.assertEqual(doc["runtime_compatibility"], "unknown")

    def test_absence_and_used_only(self):
        for data in (fixture(), fixture(record(4, 0xC0010002))):
            status, doc = inspect(data, LEVELS[3])
            self.assertEqual((status, doc["decision"]), (1, "undeclared"))

    def test_reject_malformed(self):
        data = fixture(record(4))
        for bad in [data[:i] for i in range(len(data))] + [
            fixture(record(0)),
            fixture(record(16)),
            fixture(record(4), 2),
            fixture(record(1) * 2),
            fixture(record(1, 0xC0010002) + record(4)),
            data[:18] + b"\xb7\x00" + data[20:],
            data[:-1] + b"\x01",
            data[:32] + b"\xff" * 8 + data[40:],
            data[:128] + b"\xff" * 8 + data[136:],
            data[:-12] + b"\xff" * 4 + data[-8:],
            data[:5] + b"\x02" + data[6:],
        ]:
            status, doc = inspect(bad, LEVELS[0])
            self.assertEqual(status, 2)
            self.assertNotIn("decision", doc)

    def test_regular_and_size(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "input"
            path.write_bytes(fixture())
            self.assertEqual(read_regular(path), fixture())
            with path.open("wb") as stream:
                stream.truncate(MAX_BYTES + 1)
            for bad in [path, Path(root)]:
                with self.assertRaises(Refusal):
                    read_regular(bad)


if __name__ == "__main__":
    unittest.main()
