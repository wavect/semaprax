"""Opt-in fixed syntax transport, including the receiver's pre-launch boundary."""

from io import BytesIO
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import check
import request


syntax = check.syntax
BASE = b"module demo;\n"
PACKED = b"\x01demo;\n"
PLAN = check.resident.encode([check.resident.digest(BASE), [[7, 11, "other"]]])
TAGGED = PLAN + b"S" + PACKED


class Bytes:
    """Deterministic stand-in for sender selection, without tokenizer assets."""

    def identity(self, tokenizer):
        return {"package_version": "0.12.0"}

    def count(self, data, tokenizer):
        return len(data)


class Syntax(unittest.TestCase):
    def test_exact_bytes_and_canonical_form(self):
        self.assertEqual(syntax.pack(BASE), PACKED)
        self.assertEqual(syntax.unpack(PACKED), BASE)
        source = (
            'module study;\n\npermit { process.stdout.write }\n\n'
            '@id("study.log")\nfn log(n: i64) -> i64\n'
            '    uses { process.stdout.write }\n    requires n > 0\n'
            '    ensures result == n\n{\n    println("module café");\n'
            '    n\n}\n// fn λ\t😀\r\n// final line'
        ).encode()
        for data in (b"", source, source.replace(b"\n", b"\r\n")):
            packed = syntax.pack(data)
            self.assertIsInstance(packed, bytes)
            self.assertEqual(syntax.unpack(packed), data)
            self.assertEqual(syntax.pack(syntax.unpack(packed)), packed)
        self.assertLess(len(syntax.pack(source)), len(source))
        with self.assertRaises(ValueError):
            syntax.unpack(BASE)  # decodes to the right text but omits the canonical key

    def test_limits_apply_before_and_after_expansion(self):
        limit = 256 << 10
        self.assertEqual(syntax.MAX_SOURCE, limit)
        exact = b"x" * limit
        self.assertEqual(syntax.unpack(syntax.pack(exact)), exact)
        self.assertIsNone(syntax.pack(exact + b"x"))
        with self.assertRaises(ValueError):
            syntax.unpack(exact + b"x")
        encoded = b"\x01" + b"x" * (limit - len(b"module "))
        self.assertEqual(syntax.unpack(encoded), b"module " + encoded[1:])
        with self.assertRaises(ValueError):
            syntax.unpack(encoded + b"x")

    def test_reject_controls_and_invalid_utf8(self):
        for code in [*range(9), 11, 12, *range(14, 32), 127]:
            self.assertIsNone(syntax.pack(b"a" + bytes([code]) + b"b"))
        for code in [*range(1, 9), *range(14, 32), 127]:
            key = bytes([code])
            expanded = syntax.unpack(key)
            self.assertGreater(len(expanded), 1)
            self.assertEqual(syntax.pack(expanded), key)
        for bad in (b"\xff", b"\xe2\x82", "text", None):
            self.assertIsNone(syntax.pack(bad))
            with self.assertRaises(ValueError):
                syntax.unpack(bad)
        for key in (b"\x00", b"\x0b", b"\x0c"):
            with self.assertRaises(ValueError):
                syntax.unpack(PACKED + key)

    def test_old_choices_and_complete_request_selection(self):
        counter = Bytes()
        base = b"module demo;\n" * 48
        plan = check.resident.encode([check.resident.digest(base), [[0, 0, "a"]]])
        old = {
            "raw": plan + b"R" + base,
            "packet": plan + b"P" + check.packet.pack(base, counter, "bytes"),
            "dictionary": plan + b"D" + check.literals.pack(base),
        }
        args = (base, plan, counter, "bytes")
        self.assertEqual(check.alternatives(*args), old)
        self.assertEqual(check.encode(*args), min(old.values(), key=len))
        choices = check.alternatives(*args, syntax_v1=True)
        self.assertEqual(choices, {**old, "syntax": plan + b"S" + syntax.pack(base)})
        # Make each complete wire win once. A selector counting the payload
        # alone or omitting the tag cannot pass this control.
        for wire in choices.values():
            with patch.object(counter, "count", side_effect=lambda data, token: int(data != wire)):
                self.assertEqual(check.encode(*args, syntax_v1=True), wire)
        with patch.object(counter, "count", return_value=1):
            self.assertEqual(check.encode(*args, syntax_v1=True), old["raw"])
        base = b"\x01"
        plan = check.resident.encode([check.resident.digest(base), [[0, 0, "a"]]])
        args = (base, plan, counter, "bytes")
        self.assertEqual(check.alternatives(*args, syntax_v1=True), check.alternatives(*args))

    def test_cli_requires_explicit_opt_in(self):
        for flags, expected in (([], PLAN + b"R" + BASE), (["--syntax-v1"], TAGGED)):
            out = BytesIO()
            args = ["request.py", "--base", __file__, "--tokenizer", "o200k_base", *flags]
            with (
                patch.object(sys, "argv", args),
                patch.object(sys, "stdin", SimpleNamespace(buffer=BytesIO(PLAN))),
                patch.object(sys, "stdout", SimpleNamespace(buffer=out)),
                patch.object(request, "TokenCounter", Bytes),
                patch.object(request.check.resident, "read_base", return_value=BASE),
            ):
                self.assertEqual(request.main(), 0)
            self.assertEqual(out.getvalue(), expected)

    def test_bound_plan_and_refusal_before_launch(self):
        self.assertEqual(check.split(TAGGED), (BASE, PLAN))
        states, frames = check.resident.prepare(BASE, PLAN)
        self.assertEqual(states, [BASE, b"module other;\n"])
        args = (Path(__file__).resolve(), Path.cwd())
        reply = (0, b"[0]\n[0]\n")
        with patch.object(check.resident, "invoke", return_value=reply) as invoke:
            self.assertEqual(check.run(*args, TAGGED), reply)
            invoke.assert_called_once()
            self.assertEqual(invoke.call_args.args[1], b"".join(frames))
        for bad in (
            PLAN + b"S" + BASE,
            TAGGED.replace(b"demo", b"test"),  # valid encoding, stale base digest
            TAGGED + b"\xff",
            TAGGED + b"\x00",
            PLAN + b"S" + b"\x04" * (syntax.MAX_SOURCE // 2),
        ):
            with patch.object(check.resident, "invoke") as invoke:
                with self.assertRaises(ValueError):
                    check.run(*args, bad)
                invoke.assert_not_called()
