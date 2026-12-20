import json
from pathlib import Path
import unittest
from unittest.mock import patch

import induction_controls as controls


def envelope(source, revision, argument, outcome):
    body = {
        "source": {
            "revision": revision,
            "sha256": controls.framed(b"semaprax.interpret.source.v1", source),
        },
        "function": {"stable_id": "lib.down", "name": "down"},
        "arguments": [{"index": 0, "name": "x", "type": "i64", "value": str(argument)}],
        "outcome": outcome,
    }
    payload = json.dumps(body, separators=(",", ":")).encode()
    digest = controls.framed(b"semaprax.interpret.payload.v1", payload)
    return (
        b'{"schema":"semaprax.interpret.v1","bytes":'
        + str(len(payload)).encode()
        + b',"digest":"'
        + digest.encode()
        + b'","payload":'
        + payload
        + b"}\n"
    )


class Controls(unittest.TestCase):
    def test_interpreter_observations(self):
        source, revision = b"fixture", "sha256:revision"
        for argument, code, outcome in (
            (3, 0, {"kind": "returned", "type": "i64", "value": "0"}),
            (300, 1, {"kind": "call_depth_exceeded"}),
        ):
            raw = envelope(source, revision, argument, outcome)
            result = controls.interpret_result(raw, code, source, revision, argument)
            self.assertEqual(result["outcome"], outcome)
            self.assertEqual(result["receipt"], controls.controls.digest(raw))

    def test_interpreter_rejects_drift_and_wrong_outcomes(self):
        source, revision = b"fixture", "sha256:revision"
        good = {"kind": "returned", "type": "i64", "value": "0"}
        raw = envelope(source, revision, 3, good)
        for altered, code, expected_source, expected_revision, argument in (
            (raw, 1, source, revision, 3),
            (raw, 0, b"changed", revision, 3),
            (raw, 0, source, "changed", 3),
            (raw, 0, source, revision, 300),
            (raw.replace(b'"value":"0"', b'"value":"1"'), 0, source, revision, 3),
        ):
            with (
                self.subTest(argument=argument, code=code),
                self.assertRaises(ValueError),
            ):
                controls.interpret_result(
                    altered, code, expected_source, expected_revision, argument
                )
        wrong = envelope(source, revision, 300, {"kind": "fuel_exhausted"})
        with self.assertRaises(ValueError):
            controls.interpret_result(wrong, 1, source, revision, 300)

    def test_audit_failure_refuses(self):
        class Failed:
            returncode = 1
            stdout = b""
            stderr = b""

        with (
            patch.object(controls.controls, "AUDIT", Path(__file__)),
            patch.object(Path, "read_bytes", return_value=b"data"),
            patch.object(Path, "is_dir", return_value=True),
            patch.object(controls.subprocess, "run", return_value=Failed()),
        ):
            with self.assertRaisesRegex(ValueError, "audit failed"):
                controls.run(
                    Path("/compiler"), Path("/scratch"), Path("/clang"), Path("/node")
                )
