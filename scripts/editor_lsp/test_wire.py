import importlib.util
import io
from pathlib import Path
import unittest

_spec = importlib.util.spec_from_file_location(
    "editor_wire", Path(__file__).with_name("wire.py")
)
wire = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(wire)


def framed(body):
    return b"Content-Length: " + str(len(body)).encode() + b"\r\n\r\n" + body


class Fragmented(io.BytesIO):
    def read(self, size=-1):
        return super().read(min(size, 2) if size >= 0 else 2)


class WireTests(unittest.TestCase):
    def test_content_type_charset_and_consecutive_frames(self):
        message = {"jsonrpc": "2.0", "method": "exit"}
        body = wire.compact(message)
        for charset in (b'"UTF-8"', b'"utf8"', b"UtF-8", b"utf8"):
            header = (
                b"Content-Type: application/vscode-jsonrpc\t; charset = "
                + charset
                + b"\r\nContent-Length: "
                + str(len(body)).encode()
                + b"\r\n\r\n"
            )
            with self.subTest(charset=charset):
                stream = Fragmented(header + body + wire.frame(message))
                self.assertEqual(wire.read(stream), message)
                self.assertEqual(wire.read(stream), message)
                self.assertIsNone(wire.read(stream))

    def test_invalid_content_type_parameters(self):
        body = wire.compact({"jsonrpc": "2.0", "method": "exit"})
        for suffix in (
            b'; charset="utf-8',
            b'; charset=utf-8"',
            b'; charset="utf-16"',
            b"; charset=utf-8; charset=utf-8",
            b"; other=utf-8",
            b"\x0b; charset=utf-8",
            b";\x0ccharset=utf-8",
            b"; charset\x0b=utf-8",
        ):
            packet = (
                b"Content-Type: application/vscode-jsonrpc"
                + suffix
                + b"\r\n"
                + framed(body)
            )
            with self.subTest(suffix=suffix), self.assertRaises(ValueError):
                wire.read(Fragmented(packet))

    def test_fragmented_and_concatenated(self):
        first = {
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "id": 0,
            "params": {"text": "😀"},
        }
        second = {"jsonrpc": "2.0", "method": "exit"}
        stream = Fragmented(wire.frame(first) + wire.frame(second))
        self.assertEqual(wire.read(stream), first)
        self.assertEqual(wire.read(stream), second)
        self.assertIsNone(wire.read(stream))
        body = wire.compact(second)
        header = (
            b"content-type: application/vscode-jsonrpc; charset=UTF-8\r\ncontent-length: "
            + str(len(body)).encode()
            + b"\r\n\r\n"
        )
        self.assertEqual(wire.read(Fragmented(header + body)), second)

    def test_invalid_headers_and_truncation(self):
        body = b'{"jsonrpc":"2.0","method":"exit"}'
        invalid = [
            b"Content-Length: 1\n\nX",
            b"Content-Length: 1\r\n",
            b"Content-Length: 1\r\ncontent-length: 1\r\n\r\nX",
            b"Content-Length: 0\r\n\r\n",
            b"Content-Length: 01\r\n\r\nX",
            b"Content-Length: +1\r\n\r\nX",
            b"Content-Length: 99999999\r\n\r\n",
            b"Content-Length: 5\r\n\r\n{}",
            b"X-Test: a\r\n\r\n",
            b"Content-Type: text/plain\r\nContent-Length: 1\r\n\r\nX",
            b"Content-Length: 1\r\nX: " + b"a" * wire.MAX_HEADER + b"\r\n\r\nX",
            framed(body)[:-1],
        ]
        for packet in invalid:
            with self.subTest(packet=packet[:80]), self.assertRaises(ValueError):
                wire.read(Fragmented(packet))

    def test_invalid_json_and_requests(self):
        bad = [
            b"\xff",
            b'{"jsonrpc":"2.0","method":"x","method":"y"}',
            b'{"jsonrpc":"2.0","method":"x","params":{"a":1,"a":2}}',
            b'{"jsonrpc":"2.0","method":"x","params":NaN}',
            b'{"jsonrpc":"2.0","method":"x","params":1e999}',
            b'{"jsonrpc":"2.0","method":"x","params":"\\ud800"}',
            b'{"jsonrpc":"2.0","method":"x","params":'
            + b"[" * 50
            + b"0"
            + b"]" * 50
            + b"}",
            b"[]",
            b'{"jsonrpc":"1.0","method":"x"}',
            b'{"jsonrpc":"2.0","method":""}',
            b'{"jsonrpc":"2.0","method":"x","result":null}',
            b'{"jsonrpc":"2.0","method":"x","id":true}',
            b'{"jsonrpc":"2.0","method":"x","id":null}',
            b'{"jsonrpc":"2.0","method":"x","id":2147483648}',
            b'{"jsonrpc":"2.0","method":"x","id":"' + b"a" * 257 + b'"}',
        ]
        for body in bad:
            with self.subTest(body=body[:80]), self.assertRaises(ValueError):
                wire.read(Fragmented(framed(body)))


if __name__ == "__main__":
    unittest.main()
