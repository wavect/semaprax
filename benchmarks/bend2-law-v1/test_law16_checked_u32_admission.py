#!/usr/bin/env python3
import hashlib
import importlib.util
import json
import subprocess
import tempfile
from unittest import mock
import pathlib
import unittest


ROOT = pathlib.Path(__file__).parent
SPEC = importlib.util.spec_from_file_location(
    "law16_checked_u32_admission", ROOT / "law16_checked_u32_admission.py"
)
ADMISSION = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ADMISSION)


class CheckedU32AdmissionTests(unittest.TestCase):
    def test_fixed_probes_are_distinct_and_bind_u32_success_and_overflow(self):
        success = ADMISSION.SUCCESS.read_text()
        overflow = ADMISSION.OVERFLOW.read_text()
        self.assertIn("fn successor(value: u32) -> u32", success)
        self.assertIn("requires value < 4294967295u32", success)
        self.assertIn("ensures result == value + 1u32", success)
        self.assertIn("4294967295u32 + 1u32", overflow)
        self.assertNotEqual(ADMISSION.sha256(success.encode()), ADMISSION.sha256(overflow.encode()))

    def test_commands_require_a_bound_source_placeholder(self):
        self.assertEqual(ADMISSION.command('["semaprax", "check", "{source}"]', "success")[2], "{source}")
        with self.assertRaises(ValueError):
            ADMISSION.command('["semaprax", "check"]', "success")
        with self.assertRaises(ValueError):
            ADMISSION.command("{}", "success")


    def test_only_the_recorded_compiler_and_exact_json_modes_are_allowed(self):
        for mode in ("check", "run"):
            good = ["/bin/semaprax", mode, "{source}", "--json"]
            self.assertEqual(ADMISSION.template(good[0], mode, json.dumps(good)), good)
            for bad in (["/bin/false", *good[1:]], [good[0], "fmt", *good[2:]],
                        good[:-1], [*good, "--native"], [*good, "{source}"],
                        [*good[:2], "other.spx", "--json"]):
                with self.subTest(bad=bad), self.assertRaises(ValueError):
                    ADMISSION.template(good[0], mode, json.dumps(bad))

    def observe(self, target=None, mutate=None):
        def answer(argv, **kwargs):
            exe, mode, path, flag = argv
            self.assertEqual((exe, flag), ("/bin/semaprax", "--json"))
            name = next(k for k, (p, _) in ADMISSION.PROBES.items() if str(p.resolve()) == path)
            label = f"{mode}-{name}"
            code = int(label == "run-overflow")
            out = reply(path, name, mode)
            if label == target:
                code, out, err = mutate(code, out)
            else:
                err = b""
            return subprocess.CompletedProcess(argv, code, out, err)

        with tempfile.TemporaryDirectory() as root, mock.patch.object(
                subprocess, "run", side_effect=answer):
            check = ADMISSION.template("/bin/semaprax", "check", None)
            run = ADMISSION.template("/bin/semaprax", "run", None)
            return ADMISSION.observe(check, run, pathlib.Path(root), 1)

    def test_exact_checked_and_executed_controls(self):
        for source, pinned in ADMISSION.PROBES.values():
            self.assertEqual(hashlib.sha256(source.read_bytes()).hexdigest(), pinned)
        boundary = ADMISSION.BOUNDARY.read_text()
        self.assertIn("successor(0u32)", boundary)
        self.assertIn("successor(4294967294u32)", boundary)
        self.assertIn("first == 1u32 && last == 4294967295u32", boundary)
        admitted, rows = self.observe()
        self.assertTrue(admitted)
        self.assertEqual(len(rows), 6)

    def test_check_denial_prevents_every_run(self):
        for name in ADMISSION.PROBES:
            for change in (lambda c, o: (1, b"SPX-P003", b""),
                           lambda c, o: (0, o + o, b""),
                           lambda c, o: (0, o.replace(b"verified", b"rejected"), b"")):
                admitted, rows = self.observe("check-" + name, change)
                self.assertFalse(admitted)
                self.assertEqual(set(rows), {"check-" + k for k in ADMISSION.PROBES})

    def test_conflicting_or_incomplete_execution_evidence(self):
        def timeout(code, out):
            raise subprocess.TimeoutExpired("run", 1, output=out)

        for change in (lambda c, o: (-9, o, b""), lambda c, o: (0, o, b""),
                       lambda c, o: (2, o, b""), lambda c, o: (1, b"SPX-P003", b""),
                       lambda c, o: (1, o, b"refused"), lambda c, o: (1, b"\xff", b""),
                       lambda c, o: (1, o + o, b""), lambda c, o: (1, b'{"bytes":0,' + o[1:], b""),
                       lambda c, o: (1, o.replace(b"sha256:", b"sha256:0", 1), b""), timeout):
            self.assertFalse(self.observe("run-overflow", change)[0])

    def test_wrong_semantics_even_with_fresh_payload_digest(self):
        for name, old, new in (("overflow", b'"code":1', b'"code":2'),
                               ("overflow", b'"code":1', b'"code":true'),
                               ("overflow", b"arithmetic.v1", b"contract.v1"),
                               ("overflow", b'"exhausted":false', b'"exhausted":true'),
                               ("boundary", b'"4294967295"', b'"0"'),
                               ("success", b'"value":"0"', b'"value":"1"'),
                               ("success", b'"revision":"sha256:a', b'"revision":"sha256:b'),
                               ("success", b"success.main", b"success.other")):
            def change(code, out):
                payload = wire(json.loads(out)["payload"])
                self.assertIn(old, payload)
                return code, envelope(payload.replace(old, new)), b""
            with self.subTest(name=name, old=old):
                self.assertFalse(self.observe("run-" + name, change)[0])


# Synthetic future compiler replies. No current u32 support is implied.
def wire(obj):
    return json.dumps(obj, separators=(",", ":"), ensure_ascii=False).encode()


def framed(domain, data):
    return "sha256:" + hashlib.sha256(
        domain + len(data).to_bytes(8, "little") + data).hexdigest()


def envelope(payload):
    checksum = framed(b"semaprax.interpret.payload.v1\0", payload)
    return wire(dict(schema="semaprax.interpret.v1", digest=checksum,
                     bytes=len(payload), payload=json.loads(payload))) + b"\n"


def reply(path, name, mode):
    revision = "sha256:" + "a" * 64
    if mode == "check":
        return wire(dict(status="verified", path=path, revision=revision)) + b"\n"
    source = framed(b"semaprax.interpret.source.v1\0", pathlib.Path(path).read_bytes())
    if name == "overflow":
        status = {"schema": "semaprax.status.v1", "domain_id": "semaprax.arithmetic.v1",
                  "code": 1, "class": "arithmetic", "retryable": False}
        outcome = dict(kind="failed", status=status)
    else:
        outcome = dict(kind="returned", type="i64", value="0" if name == "success" else "4294967295")
    return envelope(wire(dict(
        schema="semaprax.interpret.v1", source=dict(path=path, revision=revision, sha256=source),
        function=dict(stable_id=f"law16.checked_u32_{name}.main", name="main"), arguments=[],
        limits=dict(max_bytes=65536, max_steps=160000000),
        fuel=dict(steps_used=17, budget=160000000, exhausted=False), outcome=outcome,
        nonclaims=["no_jit_aot_or_cranelift", "no_incremental_persistence", "no_hot_reload",
                   "no_debugger_mapping", "no_target_execution", "read_only_evaluation_only"],
    )))


if __name__ == "__main__":
    unittest.main()
