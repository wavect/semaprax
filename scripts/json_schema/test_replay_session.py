"""Whole slot transcripts are checked and published as one unit."""

import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import replay_session as session
from test_replay_slots import PIN, HERE, Refusal, fixture, wire, encode
from generate import digest


def replay(request, reply, frames, pin=PIN, request_pin=None, reply_pin=None):
    return session.expand(
        session.Transcript(io.BytesIO(request), request_pin or digest(request)),
        session.Transcript(io.BytesIO(reply), reply_pin or digest(reply)),
        frames,
        pin,
    )


class Complete(unittest.TestCase):
    def test_limit_with_one_plan_per_schema(self):
        setup, ready, use, frame, packet, expanded = fixture()
        runtime = session.replay_slots.runtime_plan
        with (
            patch.object(runtime, "lower", wraps=runtime.lower) as lower,
            patch("subprocess.Popen", side_effect=AssertionError("unexpected child")),
        ):
            actual = replay(setup + use + frame * 128, ready + packet * 128, 128)
        self.assertEqual(lower.call_count, 2)
        self.assertEqual(actual, ready + session.batch.expanded_frame(expanded) * 128)

    def test_drift_truncation_and_framing(self):
        setup, ready, use, frame, packet, _ = fixture()
        request, reply = setup + use + frame * 2, ready + packet * 2
        for args in [
            (request, reply, True),
            (request, reply, 0),
            (request, reply, 129),
            (request, reply, 1),
            (request, reply, 3),
            (request[:-1], reply, 2),
            (request, reply[:-1], 2),
            (request + b"\n", reply, 2),
            (request, reply + b"x", 2),
            (request, reply, 2, PIN, digest(reply)),
            (request, reply, 2, PIN, digest(request), digest(request)),
            (setup + use + frame + frame.replace(b"1.00", b"1.0 "), reply, 2),
            (request, ready + packet + b"[" * (1 << 20) + b"\n", 2),
        ]:
            with self.assertRaises(Refusal):
                replay(*args)
        original = session.replay_slots.build_runtime.identities()
        with patch.object(
            session.replay_slots.build_runtime, "identities", side_effect=[original, {}]
        ):
            with self.assertRaises(Refusal):
                replay(request, reply, 2)

    def test_cli_withholds_early_results(self):
        setup, ready, use, frame, packet, _ = fixture()
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            request, reply = setup + use + frame * 2, ready + packet + b"[]\n"
            args = [
                sys.executable,
                "-I",
                "-B",
                str(HERE / "replay_session.py"),
                "--frames",
                "2",
                "--engine-pin",
                PIN,
            ]
            for name, data in [("requests", request), ("replies", reply)]:
                (root / name).write_bytes(data)
                args.extend(
                    ["--" + name, str(root / name), "--" + name + "-pin", digest(data)]
                )
            child = subprocess.run(args, capture_output=True, timeout=20)
            self.assertEqual((child.returncode, child.stdout), (2, b""))
            self.assertEqual(json.loads(child.stderr)["error"], "batch")

    @unittest.skipUnless(
        os.environ.get("ENGINE") and os.environ.get("ENGINE_PIN"), "set engine and pin"
    )
    def test_actual_streams(self):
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
            with self.subTest(schema=schema), tempfile.TemporaryDirectory() as work:
                root = Path(work)
                setup = wire({"schemas": [encode(schema), encode(b"true")]})
                frames = [
                    wire({"rows": [[0, '"abc"', "12"], [1, {"b64": "/w=="}]]}),
                    wire({"rows": [[1, "null"], [0, '"abc"']]}),
                    wire({"rows": [[0, "17"]]}),
                ]
                pin = os.environ["ENGINE_PIN"]
                cmd = [
                    sys.executable,
                    "-I",
                    "-B",
                    str(HERE / "validate_batch.py"),
                    "--engine",
                    os.environ["ENGINE"],
                    "--engine-pin",
                    pin,
                    "--scratch",
                    work,
                    "--session",
                    "--prepared",
                    "--slots",
                    *extra,
                ]
                # Compute the expected ordered bindings before sending documents.
                compiler = session.re2_compiler.from_arguments(_options(extra))
                model = session.replay_slots.runtime_plan
                bindings = []
                for item in (schema, b"true"):
                    plan, errors = model.lower(item, compiler)
                    bindings.append(
                        model.bind(
                            item,
                            plan,
                            errors,
                            pin,
                            session.replay_slots.build_runtime.identities(),
                            compiler,
                        )["binding"]
                    )
                start = setup + wire({"use": bindings})
                requests = start + b"".join(frames)

                def live(flags):
                    child = subprocess.run(
                        cmd + flags, input=requests, capture_output=True, timeout=60
                    )
                    self.assertEqual(child.returncode, 0, child.stderr)
                    return child.stdout

                full, replies = live([]), live(["--packet"])
                args = [
                    sys.executable,
                    "-I",
                    "-B",
                    str(HERE / "replay_session.py"),
                    "--engine-pin",
                    pin,
                    "--frames",
                    "3",
                    *extra,
                ]
                for name, data in [("requests", requests), ("replies", replies)]:
                    (root / name).write_bytes(data)
                    args.extend(
                        [
                            "--" + name,
                            str(root / name),
                            "--" + name + "-pin",
                            digest(data),
                        ]
                    )
                child = subprocess.run(args, capture_output=True, timeout=60)
                self.assertEqual(child.returncode, 0, child.stderr)
                self.assertEqual(child.stdout, full)
                self.assertEqual(len(full.splitlines()), 4)
                ready, first, second, third = replies.splitlines(keepends=True)

                def swapped(req, rep):
                    return session.expand(
                        session.Transcript(io.BytesIO(req), digest(requests)),
                        session.Transcript(io.BytesIO(rep), digest(replies)),
                        3,
                        pin,
                        compiler,
                    )

                with self.assertRaises(Refusal):
                    swapped(requests, ready + first + third + second)
                with self.assertRaises(Refusal):
                    swapped(
                        start + frames[0] + frames[2] + frames[1],
                        ready + first + third + second,
                    )


def _options(extra):
    import argparse

    parser = argparse.ArgumentParser()
    session.re2_compiler.add_arguments(parser)
    return parser.parse_args(extra)


if __name__ == "__main__":
    unittest.main()
