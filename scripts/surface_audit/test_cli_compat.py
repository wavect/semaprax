"""Negative controls and opt-in real compiler replay for the SDK probe."""

import io
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import cli_compat as cc

VERSION = "0.11.0"
HUMAN = b"semaprax 0.11.0 (commit unknown)\n"
MACHINE = b'{"schema":"semaprax.version.v1","version":"0.11.0","commit":null,"maturity":"beta","rust_min":"1.88"}\n'
HELP = b"Usage:\n" + b"".join(
    b"  semaprax check " + mode.encode() + b"\n" for mode in cc.USAGE
)
SPX = os.getenv("SPX")
SCRATCH = os.getenv("SEMAPRAX_AUDIT_SCRATCH")


class FakeCompiler(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.binary = self.root / "compiler"
        self.binary.write_bytes(b"fixture")
        self.args = (self.binary, self.root, VERSION)
        self.records = {
            "version": (["--version"], b"", 0, HUMAN, b""),
            "machine": (["version", "--json"], b"", 0, MACHINE, b""),
            "help": (["help", "check"], b"", 0, HELP, b""),
        }
        for label, flags, stdin, status, stdout, stderr in cc.cases():
            self.records[label] = (["check", *flags], stdin, status, stdout, stderr)
        self.overrides = {}

    def invoke(self, compiler, args, stdin, root):
        self.assertEqual(self.binary, compiler)
        self.assertEqual(Path(root).parent, self.root)
        for label, (flags, data, status, out, err) in self.records.items():
            if flags == args and data == stdin:
                return self.overrides.get(label, (status, out, err))
        self.fail(f"unexpected probe {args}")

    def check(self):
        with patch.object(cc, "invoke", side_effect=self.invoke):
            return cc.probe(*self.args)

    def test_exact_identity_and_missing_modes(self):
        for label, wire, reason in (
            ("version", HUMAN.replace(b"0.11.0", b"dev"), "version_drift"),
            ("machine", MACHINE.replace(b"0.11.0", b"0.11.1"), "identity_drift"),
            (
                "machine",
                MACHINE.replace(b"null", b'"' + b"1" * 40 + b'"'),
                "identity_drift",
            ),
            (
                "machine",
                MACHINE.replace(b"{", b'{"version":"0.11.0",'),
                "identity_drift",
            ),
            (
                "help",
                HELP.replace(b"--triage-json", b"--triage-json-other"),
                "help_drift",
            ),
            ("help", HELP + b"  semaprax check --batch-json\n", "help_drift"),
        ):
            self.overrides = {label: (0, wire, b"")}
            with self.subTest(label=label), self.assertRaisesRegex(ValueError, reason):
                self.check()
        sha = "1" * 40
        self.assertEqual(
            cc.identify(
                HUMAN.replace(b"commit unknown", sha.encode()),
                MACHINE.replace(b"null", json.dumps(sha).encode()),
                VERSION,
            ),
            sha,
        )

    def test_missing_corrupt_and_reordered_wire_refused(self):
        for label, old, new in (
            ("batch", cc.digest(cc.GOOD.encode()).encode(), b"sha256:wrong"),
            ("batch", cc.REVISION.encode(), b"sha256:wrong"),
            ("verdict", b'"request":', b'"request":null,"request":'),
            ("brief-error", b"[7,8]", b"[7,9]"),
            ("brief-ok", b"[0]", b"[false]"),
            ("triage", b"[[2,1,0", b"[[1,1,0"),
            ("triage-ok", b"[[1]]", b"[]"),
        ):
            code, out, err = self.records[label][2:]
            self.assertIn(old, out)
            self.overrides = {label: (code, out.replace(old, new), err)}
            with (
                self.subTest(label=label),
                self.assertRaisesRegex(ValueError, label + "_wire"),
            ):
                self.check()
        code, out, err = self.records["session"][2:]
        a, b = out.splitlines(keepends=True)
        for bad in (a, b + a, a + a + b, out.rstrip()):
            self.overrides = {"session": (code, bad, err)}
            with self.assertRaisesRegex(ValueError, "session_wire"):
                self.check()

    def test_wrong_exit_and_partial_refusal(self):
        for label in ("session", "batch", "brief-error", "refusal"):
            _, out, err = self.records[label][2:]
            self.overrides = {label: (0, out, err)}
            with self.assertRaisesRegex(ValueError, label + "_status"):
                self.check()
        self.overrides = {"refusal": (2, b"[]", self.records["refusal"][-1])}
        with self.assertRaisesRegex(ValueError, "refusal_wire"):
            self.check()

    def test_binary_pin_preflight_and_postflight(self):
        with patch.object(cc, "invoke") as invoke:
            with self.assertRaisesRegex(ValueError, "binary_drift"):
                cc.probe(*self.args, expected_sha256="sha256:" + "0" * 64)
            invoke.assert_not_called()

        def drift(*args):
            self.binary.write_bytes(b"replacement")
            return self.invoke(*args)

        with (
            patch.object(cc, "invoke", side_effect=drift),
            self.assertRaisesRegex(ValueError, "tool_changed"),
        ):
            cc.probe(*self.args)

    def test_summary_replay_and_refusals(self):
        full = self.check()
        doc = json.loads(full)
        self.assertEqual(doc["observations"], cc.digest(cc.encode(doc["probes"])))
        self.assertEqual([r["probe"] for r in doc["probes"]], list(self.records))
        compact = cc.compact(full)
        self.assertEqual(json.loads(compact)["receipt"], cc.digest(full))
        stored = self.root / "old"
        args = [
            "--compiler",
            str(self.binary),
            "--scratch",
            str(self.root),
            "--expect-version",
            VERSION,
            "--verify",
            str(stored),
        ]
        for raw, budget, reason in [
            (full, len(compact), None),
            (full, len(compact) - 1, "output_limit"),
            (b'{"compiler":"/no/other/path"}', 1024, "receipt_drift"),
            (full + b"\n", 1024, "receipt_drift"),
        ]:
            stored.write_bytes(raw)
            output = io.BytesIO()
            with (
                patch.object(cc, "invoke", side_effect=self.invoke),
                patch.object(cc.sys, "stdout", buffer=output),
                patch.object(cc.sys, "stderr", new=io.StringIO()) as err,
            ):
                self.assertEqual(
                    cc.main([*args, "--max-bytes", str(budget)]), int(bool(reason))
                )
                self.assertEqual(output.getvalue(), b"" if reason else compact)
                if reason:
                    self.assertIn(reason, err.getvalue())

    def test_real_process_rejects_malformed_and_oversized_output(self):
        for body, reason in (
            ("printf 'unexpected\\n'", "version_drift"),
            ("printf '%070000d' 0", "wire_limit"),
        ):
            self.binary.write_text("#!/bin/sh\n" + body + "\n")
            self.binary.chmod(0o700)
            with self.assertRaisesRegex(ValueError, reason):
                cc.probe(*self.args)


@unittest.skipUnless(SPX and SCRATCH, "set SPX and SEMAPRAX_AUDIT_SCRATCH")
class Live(unittest.TestCase):
    def test_real_cli_and_repeat(self):
        args = (Path(SPX), Path(SCRATCH), VERSION)
        full = cc.probe(*args)
        doc = json.loads(full)
        self.assertEqual(cc.probe(*args, expected_sha256=doc["compiler"]), full)
        self.assertEqual(len(doc["probes"]), 11)
        compact = cc.compact(full)
        self.assertEqual(json.loads(compact)["receipt"], cc.digest(full))
        print(f"CLI probe bytes full={len(full)} summary={len(compact)}")
