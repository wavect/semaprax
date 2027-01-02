"""Host boundary regressions. The container CLI is faked; no process or VM starts."""

import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

HOST = Path(__file__).resolve().with_name("run.py")
SPEC = importlib.util.spec_from_file_location("isolated_run", HOST)
run = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(run)

SOURCE = b"module sample.calc;\n"
DIGEST = hashlib.sha256(SOURCE).hexdigest()
ROOT = Path("/scratch/spx-" + "a" * 32 + "-tmp")
NAME = ROOT.name[:36]
MOUNTS = {"/spx": "/scratch/compiler", "/job": "/scratch/job"}
ARGV = ["-I", "-S", "-B", "/job/guest.py", "interpret", DIGEST, run.COMPILER]
REPLY = {"status": "ok", "code": None, "value": "42"}


def bind(target, source, options):
    return {
        "destination": target,
        "source": source,
        "options": options,
        "type": {"virtiofs": {}},
    }


def machine():
    process = dict(
        environment=list(run.IMAGE_ENV),
        executable=run.PYTHON,
        arguments=ARGV,
        terminal=False,
        user={"raw": {"userString": "65534:65534"}},
        supplementalGroups=[],
        workingDirectory="/",
    )
    config = dict(
        id=NAME,
        platform={"architecture": "arm64", "os": "linux"},
        networks=[],
        capAdd=[],
        runtimeHandler="container-runtime-linux",
        capDrop=["ALL"],
        publishedPorts=[],
        publishedSockets=[],
        readOnly=True,
        ssh=False,
        rosetta=False,
        virtualization=False,
        sysctls={},
        useInit=False,
        initProcess=process,
        image={"descriptor": {"digest": run.PIN}},
        resources={"cpus": 1, "memoryInBytes": 768 << 20},
        mounts=[bind(target, source, ["ro"]) for target, source in MOUNTS.items()],
    )
    return {
        "id": NAME,
        "status": {"networks": [], "state": "stopped"},
        "configuration": config,
    }


class BoundaryTest(unittest.TestCase):
    def setUp(self):
        self.now = 0.0
        image = [{"configuration": {"descriptor": {"digest": run.PIN}}}]
        # Each list scripts successive replies and repeats its last; exceptions are raised.
        self.replies = {
            "image": [json.dumps(image).encode()],
            "create": [NAME.encode() + b"\n"],
            "inspect": [json.dumps([machine()]).encode()],
            "start": [json.dumps(REPLY).encode()],
            "delete": [b""],
            "list": [b"unrelated\n"],
        }
        clock = SimpleNamespace(monotonic=lambda: self.now, sleep=self.advance)
        self.cli = mock.Mock(side_effect=self.answer)
        self.popen = mock.Mock(side_effect=AssertionError("process started"))
        for target, name, fake in (
            (run, "time", clock),
            (run.Budget, "cli", self.cli),
            (run.subprocess, "Popen", self.popen),
        ):
            patch = mock.patch.object(target, name, fake)
            patch.start()
            self.addCleanup(patch.stop)

    def advance(self, seconds):
        self.now += seconds

    def answer(self, verb, *_, **__):
        script = self.replies[verb]
        reply = script.pop(0) if len(script) > 1 else script[0]
        if isinstance(reply, Exception):
            raise reply
        return reply

    def execute(self, fault=None):
        """Return (CLI verbs, certified removal) after the expected reply or fault."""
        self.cli.reset_mock()
        receipt = {"removed": False}
        args = SimpleNamespace(
            compiler="/unused", operation="interpret", source_sha256=DIGEST
        )
        with mock.patch.object(run, "stage", return_value=MOUNTS):
            with (
                self.assertRaisesRegex(run.Fault, f"^{fault}$")
                if fault
                else contextlib.nullcontext()
            ):
                self.assertEqual(
                    run.execute(args, ROOT, SOURCE, run.Budget(15), receipt), REPLY
                )
        return [call.args[0] for call in self.cli.call_args_list], receipt["removed"]

    def invalid(self, data, operation, code="INVALID_REPLY"):
        raw = data if isinstance(data, bytes) else json.dumps(data).encode()
        with self.subTest(data), self.assertRaisesRegex(run.Fault, f"^{code}$"):
            run.validate(raw, operation)

    def test_guest_replies_are_strict(self):
        good = {
            "status": "ok",
            "code": None,
            "value": None,
            "revision": "sha256:" + "a" * 64,
        }
        refused = {"status": "refused", "code": "SPX-E001", "value": None}
        for data in (good, refused):
            self.assertEqual(run.validate(json.dumps(data).encode(), "check"), data)
        for change in (
            {"value": "42"},
            {"code": "X"},
            {"extra": 1},
            {"status": "done"},
            {"revision": "sha256:" + "A" * 64},
            {"status": "refused", "code": "X"},
        ):
            self.invalid(good | change, "check")
        for code in (None, "", "private text", "SPX-E001\n", "A" * 41):
            self.invalid(refused | {"code": code}, "check")
        body = json.dumps(good).encode()
        self.invalid(b'{"status":"error",' + body[1:], "check", "DUPLICATE_FIELD")
        for raw in (b"", b"\xff", b"{", body + body):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                run.validate(raw, "check")

    def test_interpret_values_are_canonical_i64(self):
        for value in ("0", "-1", str(2**63 - 1), str(-(2**63))):
            run.validate(json.dumps(REPLY | {"value": value}).encode(), "interpret")
        for value in (
            None,
            42,
            True,
            "",
            "-0",
            "+1",
            "042",
            "42\n",
            str(2**63),
            str(-(2**63) - 1),
        ):
            self.invalid(REPLY | {"value": value}, "interpret")

    def test_exact_config_starts_and_drift_never_does(self):
        verbs = ["image", "create", "inspect", "start", "delete", "list"]
        self.assertEqual(self.execute(), (verbs, True))
        verbs.remove("start")
        for label, drift in {
            "extra writable mount": lambda vm, cfg: cfg["mounts"].append(
                bind("/host", "/Users", [])
            ),
            "writable job": lambda vm, cfg: cfg["mounts"][1].update(options=[]),
            "network": lambda vm, cfg: cfg["networks"].append({"network": "default"}),
            "live network": lambda vm, cfg: vm["status"]["networks"].append(
                {"network": "default"}
            ),
            "writable root": lambda vm, cfg: cfg.update(readOnly=False),
            "secret": lambda vm, cfg: cfg["initProcess"]["environment"].append(
                "TOKEN=x"
            ),
        }.items():
            vm = machine()
            drift(vm, vm["configuration"])
            self.replies["inspect"] = [json.dumps([vm]).encode()]
            with self.subTest(label):
                self.assertEqual(self.execute("CONFIG_DRIFT"), (verbs, True))

    def test_uncertain_removal_is_never_certified(self):
        for verb, reply in (
            ("delete", run.Fault("FAILED")),
            ("list", NAME.encode() + b"\n"),
        ):
            with self.subTest(verb), mock.patch.dict(self.replies, {verb: [reply]}):
                self.assertFalse(self.execute("TEARDOWN")[1])

    def test_timeout_retries_removal(self):
        for verb in ("create", "start"):
            script = {
                verb: [run.Fault("TIMEOUT")],
                "delete": [run.Fault("FAILED"), b""],
            }
            with self.subTest(verb), mock.patch.dict(self.replies, script):
                verbs, removed = self.execute("TIMEOUT")
                self.assertEqual(
                    (verbs[-3:], removed), (["delete", "delete", "list"], True)
                )

    def test_preflight_drift_never_reaches_the_cli(self):
        base = {
            "compiler": "/unused",
            "scratch": "/unused",
            "operation": "check",
            "source-sha256": DIGEST,
            "compiler-sha256": run.COMPILER,
        }
        for change, source, code in (
            ({"source-sha256": "A" * 64}, SOURCE, "DIGEST"),
            ({}, SOURCE + b"\n", "SOURCE_DRIFT"),
            ({"compiler-sha256": "0" * 64}, SOURCE, "COMPILER_DIGEST"),
            ({}, b"\xff", "UTF8"),
            ({"timeout": "31"}, SOURCE, "TIMEOUT_RANGE"),
            ({"mount": "/"}, SOURCE, "ARGUMENTS"),
        ):
            argv = ["run.py"] + [
                f"--{key}={value}" for key, value in (base | change).items()
            ]
            with (
                self.subTest(code),
                mock.patch.object(run.sys, "argv", argv),
                mock.patch.object(run.sys, "stdin", SimpleNamespace(buffer=None)),
                mock.patch.object(run.signal, "signal"),
                mock.patch.object(run.Budget, "read", return_value=source),
                contextlib.redirect_stdout(io.StringIO()) as out,
            ):
                self.assertEqual(run.main(), 1)
                receipt = json.loads(out.getvalue())
                self.assertEqual((receipt["code"], receipt["removed"]), (code, False))
        with tempfile.TemporaryDirectory() as folder:
            compiler = Path(folder, "input")
            compiler.write_bytes(b"not the release")
            with self.assertRaisesRegex(run.Refused, "^COMPILER_DRIFT$"):
                run.stage(Path(folder), str(compiler), SOURCE, run.Budget(15))
        self.cli.assert_not_called()
        self.popen.assert_not_called()


if __name__ == "__main__":
    unittest.main()
