import hashlib
import struct
import unittest

from inspect_macho import inspect


def fixture(cpu=0x0100000C, platform=1, commands=None):
    if commands is None:
        commands = [struct.pack("<6I", 0x32, 24, platform, 0x000D0102, 0x000E0000, 0)]
    return struct.pack(
        "<8I", 0xFEEDFACF, cpu, 0, 2, len(commands), sum(map(len, commands)), 0, 0
    ) + b"".join(commands)


class Metadata(unittest.TestCase):
    def test_platform_and_architecture(self):
        for cpu, arch in [(0x0100000C, "arm64"), (0x01000007, "x86_64")]:
            for number, name in [(1, "macos"), (2, "ios"), (7, "ios-simulator")]:
                data = fixture(cpu, number)
                status, result = inspect(data, arch, name)
                self.assertEqual(status, 0)
                self.assertEqual(result["minimum_os"], "13.1.2")
                self.assertEqual(result["sha256"], hashlib.sha256(data).hexdigest())
                self.assertEqual(result["runtime_compatibility"], "unknown")
                self.assertEqual(inspect(data, arch, "ios" if name != "ios" else "macos")[0], 1)
                self.assertEqual(
                    inspect(data, "arm64" if arch == "x86_64" else "x86_64", name)[0], 1
                )

    def test_missing_and_hostile(self):
        self.assertEqual(
            inspect(fixture(commands=[]), "arm64", "macos")[1]["decision"], "undeclared"
        )
        data = fixture()
        bad = [data[:n] for n in range(len(data))]
        bad += [
            fixture(commands=[data[32:], data[32:]]),
            fixture(platform=999),
            fixture(cpu=123),
            b"\xca\xfe\xba\xbe" + data[4:],
            fixture(commands=[struct.pack("<II", 0x32, 8)]),
            fixture(commands=[struct.pack("<6I", 0x32, 24, 1, 0, 0, 1)]),
        ]
        for artifact in bad:
            with self.subTest(length=len(artifact)):
                self.assertEqual(inspect(artifact, "arm64", "macos")[0], 2)


if __name__ == "__main__":
    unittest.main()
