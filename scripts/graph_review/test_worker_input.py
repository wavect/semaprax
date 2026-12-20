"""Exercise the private Rust worker directly, bypassing Python client checks."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


SPX = os.environ.get("SPX_PREVIEW_WORKER")
SOURCE = (
    'module probe;\n\n@id("app.main")\nfn main() -> i64\n'
    "    ensures result == 0\n{\n    0\n}\n"
)
GRAPH = dict(seq=1, op="graph", source=SOURCE, function="", args=[])
CALL = dict(op="interpret", function="app.main")
READY = b"ready\n"


def frame(**changes):
    return json.dumps({**GRAPH, **changes}, separators=(",", ":")).encode() + b"\n"


@unittest.skipUnless(SPX, "set SPX_PREVIEW_WORKER to the private comparison compiler")
class WorkerInput(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.work = self.root / "private"
        self.work.mkdir()
        self.other = self.root / "outside.spx"
        self.other.write_bytes(SOURCE.encode())
        self.probe = self.work / "probe.spx"
        self.probe.write_bytes(SOURCE.encode())

    def inventory(self):
        return {
            p.relative_to(self.root): (
                os.readlink(p)
                if p.is_symlink()
                else p.read_bytes()
                if p.is_file()
                else None
            )
            for p in self.root.rglob("*")
        }

    def invoke(self, data, *argv, status=2):
        before = self.inventory()
        result = subprocess.run(
            [Path(SPX).resolve(), *argv],
            input=data,
            cwd=self.work,
            env={"LC_ALL": "C"},
            capture_output=True,
            timeout=60,
        )
        self.assertEqual(self.inventory(), before)
        self.assertEqual(result.stderr, b"")
        self.assertEqual(result.returncode, status)
        return result.stdout

    def reject(self, data):
        self.assertEqual(self.invoke(data, "--preview-worker"), READY)

    def test_serial_and_parallel_handshake_and_first_graph(self):
        serial = self.invoke(frame(), "--preview-worker-serial", status=0)
        self.assertTrue(serial.startswith(READY))
        self.assertEqual(len(serial.splitlines()), 2)
        for _ in range(3):
            self.assertEqual(self.invoke(frame(), "--preview-worker", status=0), serial)
        self.assertEqual(self.invoke(b"", "--preview-worker-serial", "extra"), b"")

    def test_duplicates_unknown_keys_and_invalid_types(self):
        for key, value in GRAPH.items():
            with self.subTest(duplicate=key):
                pair = json.dumps({key: value}).encode()
                self.reject(pair[:-1] + b"," + frame()[1:])
            with self.subTest(missing=key):
                doc = GRAPH.copy()
                del doc[key]
                self.reject(json.dumps(doc).encode() + b"\n")
        for bad in (
            dict(seq=True),
            dict(seq="1"),
            dict(op=1),
            dict(source=[]),
            dict(function=None),
            dict(args=""),
            dict(args=[1]),
            dict(path="../outside.spx"),
            dict(output="generated.spx"),
            dict(op="build"),
            dict(function="app.main"),
            dict(args=["1"]),
        ):
            with self.subTest(bad=bad):
                self.reject(frame(**bad))
        self.reject(json.dumps(list(GRAPH.values())).encode() + b"\n")

    def test_sequence_and_incomplete_input(self):
        first = frame()
        self.reject(frame(seq=2) + first)
        self.reject(first[:-1])
        self.reject(first[:20])
        self.reject(first[:-1] + first)
        self.reject(b"\xff\n" + first)
        good = self.invoke(first, "--preview-worker", status=0)
        self.assertTrue(good.startswith(READY))
        reply = json.loads(good[len(READY) :])
        self.assertEqual(
            reply["request"], "sha256:" + hashlib.sha256(first).hexdigest()
        )
        self.assertEqual((reply["seq"], reply["code"]), (1, 0))
        for bad in (first, frame(seq=3), frame(seq=2)[:-1]):
            with self.subTest(bad=bad):
                # The completed response survives. No bytes from a rejected frame.
                self.assertEqual(self.invoke(first + bad, "--preview-worker"), good)

    def test_frame_limit_includes_line_feed(self):
        first = frame()
        exact = first[:-1].ljust((8 << 20) - 1) + b"\n"
        reply = self.invoke(exact, "--preview-worker", status=0)
        self.assertEqual(
            json.loads(reply[len(READY) :])["request"],
            "sha256:" + hashlib.sha256(exact).hexdigest(),
        )
        self.reject(exact[:-1] + b" \n")
        self.reject(frame(source=SOURCE.ljust((1 << 20) + 1)))

    def test_only_exact_regular_probe_is_admitted(self):
        for op in ("interpret", "trace"):
            with self.subTest(op=op):
                request = frame(op=op, function="app.main")
                self.probe.write_bytes(SOURCE.encode())
                output = self.invoke(request, "--preview-worker", status=0)
                self.assertEqual(json.loads(output[len(READY) :])["code"], 0)
                self.reject(frame(op=op, function="app.main", path="../outside.spx"))
                self.probe.write_bytes(SOURCE.encode() + b"\n")
                self.reject(request)
                self.probe.unlink()
                self.reject(request)
                self.probe.symlink_to(self.other)
                self.reject(request)
                self.probe.unlink()

    def test_unexpected_paths_and_unsupported_arguments(self):
        self.reject(frame(op="trace", function="app.main", args=["0"]))
        self.reject(frame(**CALL, args=["\0"]))
        self.reject(frame(**CALL, args=["1"] * 257))
        self.reject(frame(op="interpret", function="--contract-trace"))
        call = ("interpret", "probe.spx", "--function", "app.main")
        for argv in (
            ("--preview-worker", "../outside.spx"),
            ("graph", "../outside.spx"),
            ("interpret", "../outside.spx", "--function", "app.main"),
            (*call, "--contract-trace", "--arg", "0"),
            (*call, "--arg", "0", "--contract-trace"),
        ):
            with self.subTest(argv=argv):
                self.assertEqual(self.invoke(b"", *argv), b"")
