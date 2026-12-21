"""Saved prepared-slot packets replay without launching a validation engine."""

import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

from admission import Refusal
import build_runtime
import diagnostic_batch
import replay_slots
import runtime_plan
import validate_batch as batch

HERE = Path(__file__).resolve().parent
PIN = "sha256:" + "a" * 64


def wire(value):
    return (
        json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n"
    ).encode()


def encode(data):
    return base64.b64encode(data).decode("ascii")


def fixture():
    schemas = [b'{"type":"integer"}', b'{"type":"string"}']
    setup = wire({"schemas": [encode(s) for s in schemas]})
    sources = build_runtime.identities()
    reports = []
    for schema in schemas:
        plan, rows = runtime_plan.lower(schema)
        reports.append(runtime_plan.bind(schema, plan, rows, PIN, sources))
    bindings = [r["binding"] for r in reports]
    ready, use = wire({"ready": bindings}), wire({"use": bindings})
    frame = wire(
        {
            "rows": [
                [1, r'"\u0030"', ' "🦉" '],
                [0, "  1.00  ", '{"x":0,"x":1}'],
                [1, {"b64": "/w=="}],
            ]
        }
    )
    rows = batch._slot_rows(frame[:-1], schemas)
    mapping = dict(zip(schemas, reports, strict=True))
    inputs = [(mapping[s], mapping[s]["binding"], doc) for s, doc in rows]
    packet = diagnostic_batch.mixed_packet(inputs, [[0], [0], [0], [1, 0], [1, 0]])
    return (
        setup,
        ready,
        use,
        frame,
        packet,
        diagnostic_batch.expand_mixed(packet, inputs),
    )


class ReplaySlots(unittest.TestCase):
    def test_roundtrip_exact_bytes_and_no_engine(self):
        setup, ready, use, frame, packet, expected = fixture()
        with patch(
            "subprocess.Popen", side_effect=AssertionError("unexpected process")
        ):
            self.assertEqual(
                replay_slots.expand(setup, ready, use, frame, packet, PIN), expected
            )
        self.assertIn(b'"errors"', expected)
        changed = frame.replace(b"1.00", b"1.0 ")
        with self.assertRaises(Refusal):
            replay_slots.expand(setup, ready, use, changed, packet, PIN)

    def test_refusals(self):
        setup, ready, use, frame, packet, _ = fixture()
        pins = json.loads(ready)["ready"]
        alternatives = [
            (setup, wire({"ready": pins[::-1]}), use, frame, packet, PIN),
            (setup, ready, wire({"use": pins[::-1]}), frame, packet, PIN),
            (setup, ready, wire({"use": [pins[0], pins[0]]}), frame, packet, PIN),
            (setup, ready, use, wire({"rows": [[True, "1"]]}), packet, PIN),
            (setup, ready, use, wire({"rows": [[0, {"b64": "e31="}]]}), packet, PIN),
            (setup, ready, use, wire({"rows": [[2, "0"]]}), packet, PIN),
            (setup, ready, use, b'{"rows":[],"rows":[]}\n', packet, PIN),
            (setup[:-1], ready, use, frame, packet, PIN),
            (setup, ready, use, frame + frame, packet, PIN),
            (setup, ready, use, frame, packet + b" ", PIN),
            (setup, ready, use, frame, packet, "sha256:" + "b" * 64),
            (
                wire({"schemas": [encode(b"true"), encode(b"true")]}),
                ready,
                use,
                frame,
                packet,
                PIN,
            ),
        ]
        for args in alternatives:
            with self.subTest(args=args[:2]), self.assertRaises(Refusal):
                replay_slots.expand(*args)

    def test_cli_no_partial_stdout(self):
        setup, ready, use, frame, packet, expected = fixture()
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            paths = []
            for name, contents in zip(
                ("setup", "ready", "use", "frame"),
                (setup, ready, use, frame),
                strict=True,
            ):
                path = root / name
                path.write_bytes(contents)
                paths += ["--" + name, str(path)]
            command = [
                sys.executable,
                "-I",
                "-B",
                str(HERE / "replay_slots.py"),
                "--engine-pin",
                PIN,
                *paths,
            ]
            result = subprocess.run(
                command, input=packet, capture_output=True, timeout=30
            )
            self.assertEqual(
                (result.returncode, result.stdout), (0, expected), result.stderr
            )
            (root / "use").write_bytes(b'{"use":[]}\n')
            result = subprocess.run(
                command, input=packet, capture_output=True, timeout=30
            )
            self.assertEqual(result.returncode, 2)
            self.assertEqual(result.stdout, b"")
            self.assertTrue(result.stderr)

    @unittest.skipUnless(
        os.environ.get("ENGINE") and os.environ.get("ENGINE_PIN"),
        "ENGINE and ENGINE_PIN required",
    )
    def test_live_v6_and_optional_v7(self):
        profiles = [(b'{"type":"integer"}', [])]
        if os.environ.get("RE2_COMPILER") and os.environ.get("RE2_PIN"):
            profiles.append(
                (
                    b'{"type":"string","pattern":"^a"}',
                    [
                        "--re2-compiler",
                        os.environ["RE2_COMPILER"],
                        "--re2-pin",
                        os.environ["RE2_PIN"],
                    ],
                )
            )
        for schema, extra in profiles:
            with self.subTest(profile=extra), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                setup = wire({"schemas": [encode(schema), encode(b"true")]})
                frame = wire(
                    {"rows": [[0, '"abc"', "1"], [1, '{"x":0,"x":1}', {"b64": "/w=="}]]}
                )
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
                    str(root),
                    "--session",
                    "--prepared",
                    "--slots",
                    *extra,
                ]

                def live(packet):
                    proc = subprocess.Popen(
                        common + (["--packet"] if packet else []),
                        stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE,
                        stderr=subprocess.PIPE,
                    )
                    try:
                        proc.stdin.write(setup)
                        proc.stdin.flush()
                        ready = proc.stdout.readline()
                        self.assertTrue(
                            ready,
                            proc.stderr.read()
                            if proc.poll() is not None
                            else "no ready",
                        )
                        use = wire({"use": json.loads(ready)["ready"]})
                        proc.stdin.write(use + frame)
                        proc.stdin.close()
                        response = proc.stdout.readline()
                        trailing = proc.stdout.read()
                        err = proc.stderr.read()
                        self.assertEqual(proc.wait(timeout=60), 0, err)
                        self.assertEqual(trailing, b"")
                        return ready, use, response
                    finally:
                        if proc.poll() is None:
                            proc.kill()
                            proc.wait()
                        for stream in (proc.stdin, proc.stdout, proc.stderr):
                            if stream is not None:
                                stream.close()

                ready, use, packet = live(True)
                ready2, use2, expanded = live(False)
                self.assertEqual((ready, use), (ready2, use2))
                expanded_lines = b"".join(wire(row) for row in json.loads(expanded))
                args = [
                    sys.executable,
                    "-I",
                    "-B",
                    str(HERE / "replay_slots.py"),
                    "--engine-pin",
                    os.environ["ENGINE_PIN"],
                    *extra,
                ]
                for name, data in [
                    ("setup", setup),
                    ("ready", ready),
                    ("use", use),
                    ("frame", frame),
                ]:
                    path = root / name
                    path.write_bytes(data)
                    args += ["--" + name, str(path)]
                result = subprocess.run(
                    args, input=packet, capture_output=True, timeout=60
                )
                self.assertEqual(
                    (result.returncode, result.stdout),
                    (0, expanded_lines),
                    result.stderr,
                )


if __name__ == "__main__":
    unittest.main()
