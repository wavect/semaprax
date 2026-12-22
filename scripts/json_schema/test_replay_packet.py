"""Offline replay rejects stale or corrupt packets and preserves output bytes."""

import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from admission import Refusal
import build_runtime
import diagnostic_batch
import replay_packet
import runtime_plan

HERE = Path(__file__).resolve().parent
PIN = "sha256:" + "a" * 64


def request(document=b"1", schema=b'{"type":"integer"}'):
    def enc(value):
        return base64.b64encode(value).decode("ascii")

    return json.dumps(
        {
            "schemas": [enc(schema)],
            "documents": [{"schema": 0, "document": enc(document)}],
        },
        separators=(",", ":"),
    ).encode()


def fixture(document=b"1", schema=b'{"type":"integer"}'):
    plan, rows = runtime_plan.lower(schema)
    report = runtime_plan.bind(schema, plan, rows, PIN, build_runtime.identities())
    inputs = [(report, report["binding"], document)]
    packet = diagnostic_batch.mixed_packet(inputs, [[0]])
    return packet, diagnostic_batch.expand_mixed(packet, inputs)


class ReplayPacket(unittest.TestCase):
    def test_roundtrip_and_refusals(self):
        packet, expected = fixture()
        self.assertEqual(replay_packet.expand(request(), packet, PIN), expected)
        for req, raw, pin in (
            (request(b"2"), packet, PIN),
            (request(schema=b'{"type":"number"}'), packet, PIN),
            (request(), packet, "sha256:" + "b" * 64),
            (request(), packet, "invalid"),
            (request(), packet[:-2], PIN),
            (request(), packet + b" ", PIN),
        ):
            with self.subTest(req=req, pin=pin), self.assertRaises(Refusal):
                replay_packet.expand(req, raw, pin)

    def test_cli(self):
        packet, expected = fixture()
        with tempfile.TemporaryDirectory(dir=HERE) as directory:
            path = Path(directory) / "request.json"
            path.write_bytes(request())
            command = [
                sys.executable,
                "-I",
                "-B",
                str(HERE / "replay_packet.py"),
                "--engine-pin",
                PIN,
                "--request",
                str(path),
            ]
            result = subprocess.run(command, input=packet, capture_output=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, expected)
            result = subprocess.run(command, input=packet[:-2], capture_output=True)
            self.assertEqual(result.returncode, 2)
            self.assertEqual(result.stdout, b"")

    @unittest.skipUnless(
        os.environ.get("ENGINE") and os.environ.get("ENGINE_PIN"),
        "set ENGINE and ENGINE_PIN",
    )
    def test_live_roundtrip(self):
        with tempfile.TemporaryDirectory(dir=HERE) as directory:
            path = Path(directory) / "request.json"
            data = request(b'"bad"')
            path.write_bytes(data)
            common = [
                sys.executable,
                "-I",
                "-B",
                str(HERE / "validate_batch.py"),
                "--engine",
                os.environ["ENGINE"],
                "--engine-pin",
                os.environ["ENGINE_PIN"],
                "--scratch",
                directory,
            ]
            packet = subprocess.run(
                common + ["--packet"], input=data, capture_output=True
            )
            expected = subprocess.run(common, input=data, capture_output=True)
            self.assertEqual(packet.returncode, 0, packet.stderr)
            self.assertEqual(expected.returncode, 0, expected.stderr)
            replay = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    str(HERE / "replay_packet.py"),
                    "--engine-pin",
                    os.environ["ENGINE_PIN"],
                    "--request",
                    str(path),
                ],
                input=packet.stdout,
                capture_output=True,
            )
            self.assertEqual(replay.returncode, 0, replay.stderr)
            self.assertEqual(replay.stdout, expected.stdout)


if __name__ == "__main__":
    unittest.main()
