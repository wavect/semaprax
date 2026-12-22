import os
from pathlib import Path
import tempfile
import unittest

import native_wire
from runtime_channel import Channel

HERE = Path(__file__).resolve().parent


class ProtocolTests(unittest.TestCase):
    def test_extra_bytes_at_shutdown(self):
        with tempfile.TemporaryDirectory(dir=HERE) as name:
            work = Path(name)
            engine = work / "engine"
            engine.write_text(
                "#!/usr/bin/python3\nimport sys\nsys.stdin.buffer.read()\nprint('unexpected')\n"
            )
            engine.chmod(0o700)
            with self.assertRaisesRegex(RuntimeError, "trailing"):
                with Channel(engine, work):
                    pass

    def test_bad_response_and_early_eof(self):
        for body in ("os.write(1, b'\\xff\\xff\\xff\\xff')", "pass"):
            with self.subTest(body=body), tempfile.TemporaryDirectory(dir=HERE) as name:
                work = Path(name)
                engine = work / "engine"
                engine.write_text(
                    "#!/usr/bin/python3\nimport os\nos.read(0, 4096)\n" + body + "\n"
                )
                engine.chmod(0o700)
                with Channel(engine, work) as channel:
                    with self.assertRaises((ValueError, RuntimeError, BrokenPipeError)):
                        channel.exchange(b"12345678")

    def test_rejects_bad_request_size(self):
        with tempfile.TemporaryDirectory(dir=HERE) as name:
            work = Path(name)
            engine = work / "engine"
            engine.write_text(
                "#!/usr/bin/python3\nimport sys\nsys.stdin.buffer.read()\n"
            )
            engine.chmod(0o700)
            with Channel(engine, work) as channel:
                with self.assertRaises(ValueError):
                    channel.exchange(b"")


@unittest.skipUnless(
    os.environ.get("ENGINE") and Path(os.environ["ENGINE"]).is_absolute(),
    "absolute ENGINE required",
)
class LiveTests(unittest.TestCase):
    def test_multiple_exchanges(self):
        with tempfile.TemporaryDirectory(dir=HERE) as name:
            with Channel(Path(os.environ["ENGINE"]), Path(name)) as channel:
                for docs in ([b"0"], [b"", b"false"]):
                    raw = channel.exchange(
                        b"\x00\x02\x00\x02" + native_wire.request(docs)
                    )
                    expected = [[0] if d else [1, 0] for d in docs]
                    self.assertEqual(native_wire.response(raw, docs), expected)


if __name__ == "__main__":
    unittest.main()
