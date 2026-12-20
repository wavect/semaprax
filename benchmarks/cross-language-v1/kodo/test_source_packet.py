import json
from pathlib import Path
import unittest
from unittest.mock import patch

from source_packet import digest, pack, template, unpack

HERE = Path(__file__).resolve().parent


class SourcePacket(unittest.TestCase):
    def test_exact_ten_fixtures_and_individual(self):
        files = [
            (f"v{i:03}.spx", (HERE / f"v{i:03}.spx").read_bytes()) for i in range(1, 11)
        ]
        self.assertTrue(all(template(source) is not None for _, source in files))
        self.assertEqual(unpack(pack(files)), files)
        self.assertEqual(unpack(pack(files, raw_only=True)), files)
        for item in files:
            self.assertEqual(unpack(pack([item])), [item])

    def test_fallback_keeps_comments_and_unicode(self):
        files = [("odd.spx", "// café\nmodule odd;\n".encode()), ("empty.spx", b"")]
        packet = pack(files)
        self.assertEqual([row[1] for row in json.loads(packet)["files"]], ["r", "r"])
        self.assertEqual(unpack(packet), files)
        self.assertNotEqual(digest(files), digest(list(reversed(files))))

    def test_refuse_tamper_and_invalid(self):
        packet = pack([("a.spx", b"module a;\n")])
        doc = json.loads(packet)
        for modified in (
            packet[:-1],
            b" " + packet,
            packet.replace(b"module a;", b"module b;"),
            b'{"schema":"x","schema":"x","digest":"x","files":[]}',
            b"\xff",
        ):
            with self.subTest(modified=modified[:30]), self.assertRaises(ValueError):
                unpack(modified)
        doc["files"][0].append("extra")
        with self.assertRaises(ValueError):
            unpack(
                (json.dumps(doc, sort_keys=True, separators=(",", ":")) + "\n").encode()
            )
        for files in (
            [],
            [("a", b"x"), ("a", b"y")],
            [("../a", b"x")],
            [("a", b"\xff")],
        ):
            with self.subTest(files=files), self.assertRaises(ValueError):
                pack(files)

    def test_small_limits(self):
        with patch("source_packet.MAX_FILES", 1), self.assertRaises(ValueError):
            pack([("a", b""), ("b", b"")])
        with patch("source_packet.MAX_FILE", 1), self.assertRaises(ValueError):
            pack([("a", b"ab")])
        with patch("source_packet.MAX_TOTAL", 1), self.assertRaises(ValueError):
            pack([("a", b"a"), ("b", b"b")])
        with patch("source_packet.MAX_WIRE", 1), self.assertRaises(ValueError):
            pack([("a", b"")])


if __name__ == "__main__":
    unittest.main()
