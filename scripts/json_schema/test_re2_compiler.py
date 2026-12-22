"""Opt-in pattern dialect, compiler controls, runtime execution and replay."""

import base64
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from admission import Refusal
import build_runtime
import native_wire
import re2_compiler
import replay_packet
import runtime_plan
from table import digest, encode, pack, unpack

HERE = Path(__file__).resolve().parent
TOOLS = ("ENGINE", "ENGINE_PIN", "RE2_COMPILER", "RE2_PIN")


def b64(data):
    return base64.b64encode(data).decode("ascii")


def request(schema, *documents):
    return encode(
        {
            "schemas": [b64(schema)],
            "documents": [{"schema": 0, "document": b64(doc)} for doc in documents],
        }
    )


def broken_tables():
    # One accepting state with a single self-loop covering the full alphabet.
    data = bytes.fromhex("0010 0002 0001 0008 0001 01 10ffff 0000")
    re2_compiler.validate(data, "")
    for pos, value in [
        (1, 15),
        (2, 1),
        (3, 3),
        (5, 0),
        (7, 9),
        (9, 2),
        (10, 2),
        (11, 17),
        (12, 0),
        (15, 1),
    ]:
        yield data[:pos] + bytes([value]) + data[pos + 1 :]
    yield data[:-1]


class Framing(unittest.TestCase):
    def test_bad_rows(self):
        for table in broken_tables():
            with self.subTest(table=table), self.assertRaises(Refusal) as failure:
                re2_compiler.validate(table, "/pattern")
            self.assertEqual(
                (failure.exception.code, failure.exception.path),
                ("re2-table", "/pattern"),
            )

    def test_faulty_producer(self):
        with tempfile.TemporaryDirectory(dir=HERE) as name:
            tool = Path(name) / "tool"
            for body, reason in [
                ("printf malformed", "re2-table"),
                ("exit 4", "re2-compiler"),
                ("/usr/bin/head -c 65536 /dev/zero", "re2-table"),
            ]:
                tool.write_text("#!/bin/sh\n" + body + "\n")
                tool.chmod(0o700)
                with self.subTest(body=body), self.assertRaises(Refusal) as failure:
                    re2_compiler.Compiler(tool, digest(tool.read_bytes()))(
                        "", "/pattern"
                    )
                self.assertEqual(failure.exception.code, reason)


@unittest.skipUnless(
    all(os.getenv(k) for k in TOOLS), "pinned RE2 producer and engine required"
)
class Live(unittest.TestCase):
    def setUp(self):
        self.tool = Path(os.environ["RE2_COMPILER"])
        self.compiler = re2_compiler.Compiler(self.tool, os.environ["RE2_PIN"])
        self.engine = Path(os.environ["ENGINE"])
        self.pin = os.environ["ENGINE_PIN"]
        work = tempfile.TemporaryDirectory(dir=HERE)
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.args = ["--re2-compiler", str(self.tool), "--re2-pin", self.compiler.pin]

    def cli(self, raw, *options, status=0, flags=None):
        command = [
            sys.executable,
            "-I",
            "-B",
            HERE / "validate_batch.py",
            "--scratch",
            self.root,
            "--engine",
            self.engine,
            "--engine-pin",
            self.pin,
            *(self.args if flags is None else flags),
            *options,
        ]
        result = subprocess.run(command, input=raw, capture_output=True, timeout=30)
        self.assertEqual(result.returncode, status, result.stderr)
        self.assertEqual(list(self.root.iterdir()), [])
        if status:
            self.assertFalse(result.stdout)
            return json.loads(result.stderr)
        self.assertFalse(result.stderr)
        return result.stdout

    def test_syntax_limits_and_tool_selection(self):
        for regex, reason in [
            (r"(?=abc)", "re2-syntax"),
            (r"(a)\1", "re2-syntax"),
            ("x" * 257, "re2-limit"),
            ("(a|b)*a(a|b){12}", "re2-limit"),
        ]:
            error = self.cli(request(encode(dict(pattern=regex)), b'"abc"'), status=2)
            self.assertEqual(error, {"error": reason, "path": "/pattern"})
        raw = request(b'{"pattern":"(?i)^ab$"}', b'"AB"')
        for flags, reason in [
            ([], "pattern-unsupported"),
            (self.args[:2], "re2-tools"),
            (self.args[:-1] + [digest(b"different")], "re2-pin"),
        ]:
            self.assertEqual(self.cli(raw, status=2, flags=flags)["error"], reason)

    def test_dialect_and_large_repetition(self):
        raw = request(rb'{"pattern":"^.$"}', rb'"\r"', rb'"\n"', rb'"\u2028"')
        for flags, expected in [
            (self.args, [False, True, False]),
            ([], [True, True, True]),
        ]:
            self.assertEqual(
                [
                    bool(json.loads(line)["errors"])
                    for line in self.cli(raw, flags=flags).splitlines()
                ],
                expected,
            )
        raw = request(
            b'{"pattern":"^a{1000}$"}',
            *(b'"' + b"a" * n + b'"' for n in (999, 1000, 1001)),
        )
        self.assertEqual(
            [bool(json.loads(line)["errors"]) for line in self.cli(raw).splitlines()],
            [True, False, True],
        )

    def test_overlapping_keys(self):
        schema = rb'{"patternProperties":{"(?i)^a":{"type":"string"},"z$":{"pattern":"^[[:digit:]]+$"}},"additionalProperties":false}'
        raw = request(schema, rb'{"\u0041/z":"x","q":0}', rb'{"Az":"123"}')
        first, second = map(json.loads, self.cli(raw).splitlines())
        self.assertEqual(
            [(e["keyword"], e["instancePath"], e["offset"]) for e in first["errors"]],
            [("pattern", "/A~1z", 12), ("additionalProperties", "/q", 20)],
        )
        self.assertEqual(second, {"errors": [], "truncated": False})

    def test_bindings_and_offline_replay(self):
        schema = b'{"pattern":"^ok$"}'
        raw = request(schema, b'"ok"', b'"bad"')
        reply = self.cli(raw, "--packet")
        expanded = self.cli(raw)
        self.assertEqual(
            replay_packet.expand(raw, reply, self.pin, self.compiler), expanded
        )
        for packet, tool in [
            (reply, None),
            (self.cli(raw, "--packet", flags=[]), self.compiler),
        ]:
            with self.assertRaises(Refusal):
                replay_packet.expand(raw, packet, self.pin, tool)
        path = self.root / "request"
        path.write_bytes(raw)
        run = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                HERE / "replay_packet.py",
                "--request",
                path,
                "--engine-pin",
                self.pin,
                *self.args,
            ],
            input=reply,
            capture_output=True,
            timeout=20,
        )
        self.assertEqual((run.returncode, run.stdout, run.stderr), (0, expanded, b""))
        plan, errors = runtime_plan.lower(schema, self.compiler)
        report = runtime_plan.bind(
            schema, plan, errors, self.pin, build_runtime.identities(), self.compiler
        )
        table = pack(report)
        self.assertEqual(unpack(table, report["binding"]), report)
        self.assertEqual(json.loads(table)[0], "spx.schema.7")
        for changed in (digest(b"stale"), None):
            edited = json.loads(table)
            if changed:
                edited[5]["re2-compiler"] = changed
            else:
                del edited[5]["re2-compiler"]
            with self.assertRaises(Refusal):
                unpack(encode(edited), report["binding"])

    def test_prepared_and_interactive(self):
        schema = rb'{"pattern":"\\bword\\b"}'
        raw = request(schema, b'"word"')
        self.assertEqual(
            self.cli(raw * 2, "--session"), b'[{"errors":[],"truncated":false}]\n' * 2
        )
        plan, rows = runtime_plan.lower(schema, self.compiler)
        pin = runtime_plan.bind(
            schema, plan, rows, self.pin, build_runtime.identities(), self.compiler
        )["binding"]
        setup = encode(dict(schemas=[b64(schema)]))
        frame = encode(dict(bindings=[pin], documents=json.loads(raw)["documents"]))
        self.assertEqual(
            self.cli(setup + frame, "--session", "--prepared"),
            encode(dict(ready=[pin])) + b'[{"errors":[],"truncated":false}]\n',
        )

    def test_cached_tool_drift(self):
        tool = self.root / "copy"
        shutil.copy2(self.tool, tool)
        compiler = re2_compiler.Compiler(tool, self.compiler.pin)
        self.assertTrue(compiler("abc", ""))
        tool.write_bytes(b"replaced")
        with self.assertRaises(Refusal) as failure:
            compiler("abc", "")
        self.assertEqual(failure.exception.code, "tool-drift")

    def test_cache_scoped_to_invocation(self):
        first = b'{"pattern":"^a$"}'
        second = b'{"patternProperties":{"^a$":true}}'
        with patch("re2_compiler.invoke", wraps=re2_compiler.invoke) as launch:
            for schema in (first, second, first):
                runtime_plan.lower(schema, self.compiler)
            self.assertEqual(launch.call_count, 1)
            runtime_plan.lower(
                first, re2_compiler.Compiler(self.tool, self.compiler.pin)
            )
            self.assertEqual(launch.call_count, 2)

    def test_engine_rejects_bad_tables(self):
        for table in broken_tables():
            plan = bytes.fromhex("000a 0027 000a 0003 000a") + table
            frame = len(plan).to_bytes(2, "big") + plan + native_wire.request([b'"x"'])
            run = subprocess.run(
                [self.engine], input=frame, capture_output=True, timeout=10
            )
            self.assertNotEqual(run.returncode, 0)
            self.assertEqual(run.stdout, b"")
