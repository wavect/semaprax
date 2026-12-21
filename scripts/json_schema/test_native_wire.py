import unittest

from admission import Refusal
import native_wire as wire


def frame(*rows):
    return (
        wire.MAGIC
        + bytes([len(rows)])
        + b"".join(
            bytes([len(row)]) + b"".join(w.to_bytes(8, "big", signed=True) for w in row)
            for row in rows
        )
    )


class NativeWireTest(unittest.TestCase):
    def test_request_and_response(self):
        docs = [b"{}", b""]
        self.assertEqual(wire.request(docs), wire.MAGIC + b"\x02\0\0\0\x02{}\0\0\0\0")
        self.assertEqual(
            wire.response(frame([12288, 0], [1, 0]), docs), [[12288, 0], [1, 0]]
        )
        self.assertEqual(wire.response(frame([12288] * 65), [b"{}"]), [[12288] * 65])

    def test_rejects_bad_requests(self):
        for docs in ([], [b"x"] * 33, [bytearray()], [b"x" * 4097]):
            with self.subTest(docs=docs), self.assertRaises(Refusal):
                wire.request(docs)

    def test_rejects_bad_responses(self):
        for raw in (
            b"",
            frame([0]) + b"x",
            frame([]),
            frame([-1, 0]),
            frame([0, 0]),
            frame([12288]),
            frame([1, 12288, 0]),
            frame([8192, 0]),
            frame([12290, 0]),
            frame([0])[:-1],
            frame([12288] * 64),
        ):
            with self.subTest(raw=raw), self.assertRaises(Refusal):
                wire.response(raw, [b"{}"])


if __name__ == "__main__":
    unittest.main()
