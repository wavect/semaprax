"""Exact import comparison, replay and least-privilege controls."""

from copy import deepcopy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import adapter_review as a

ROOT = Path(__file__).resolve().parents[2]
LIFECYCLE = ROOT / "examples/lifecycle.spx"
CALLBACK = ROOT / "examples/calculator-rust/callback.spx"
GRAPH = ROOT / "tests/snapshots/lifecycle.graph.json"
KEY = "platform.token.finalize"
RUST = "calculator.callback.adjust"
PINS = {key: a.review.digest(key.encode()) for key in ("driver", "reader", "compiler")}
SPX = os.getenv("SPX")
encode = a.review.encode


def fixture():
    return a.candidate(GRAPH.read_bytes(), LIFECYCLE.read_bytes(), PINS)


class Adapter(unittest.TestCase):
    def test_imported_finalizer_and_failure(self):
        profile = fixture()
        binding = profile["bindings"][KEY]
        self.assertEqual(
            binding["contract"]["drops"], {"platform.token.drop": "platform.token"}
        )
        self.assertEqual(binding["contract"]["failure"], {"kind": "infallible"})
        param = binding["contract"]["parameters"][0]
        self.assertTrue(param["consumes_on_failure"])
        self.assertEqual(param["ownership_mode"], "own")
        self.assertEqual(binding["required_authority"], ["platform.token.release"])
        self.assertEqual(binding["digest"], a.signature(KEY, binding))
        self.assertTrue(a.compare(profile, encode(profile), False)["match"])

    def test_reject_incomplete_graph(self):
        for kind, field, value in [
            ("resource_drop", "import_key", "different"),
            ("resource_drop", "owner", "absent"),
            ("interface", "imports", []),
            ("interface", "imports", [KEY, KEY]),
            ("import", "kind", "unmodeled"),
            ("variant", "identity_origin", "explicit"),
            ("case_field", "id", "unmodeled.field"),
            ("import", "persistent", False),
            ("import", "import_key", "other"),
            ("import", "required_authority", None),
            ("import", "effects", ["a", "a"]),
            ("import", "result", {"type": "unit"}),
            ("import", "parameters", [{"type_id": "unit"}]),
            ("import", "failure", {"kind": "status"}),
        ]:
            doc = json.loads(GRAPH.read_bytes())
            node = next(n for n in doc["nodes"] if n["kind"] == kind)
            node[field] = value
            with (
                self.subTest(field=field, value=value),
                self.assertRaises((ValueError, KeyError)),
            ):
                a.candidate(encode(doc), b"", PINS)

    def test_binding_and_token_axes_are_independent(self):
        profile = fixture()
        baseline = deepcopy(profile)
        row = baseline["bindings"][KEY]
        row["owner"] = "other.owner"
        row["effects"] = ["platform.token"]
        row["required_authority"] = ["filesystem.read"]
        row["digest"] = a.signature(KEY, row)
        result = a.compare(profile, encode(baseline), True)
        delta = result["changes"][KEY]
        self.assertFalse(result["match"])
        self.assertEqual(delta["retargeted"], ["owner"])
        self.assertNotIn("contract", delta)
        self.assertEqual(
            delta["required_authority"],
            dict(excess=["platform.token.release"], shortfall=["filesystem.read"]),
        )
        self.assertEqual(delta["effects"]["shortfall"], ["platform.token"])

    def test_aliases_and_same_family_different_operations_do_not_match(self):
        baseline = fixture()
        row = baseline["bindings"][KEY]
        row["required_authority"] = ["filesystem.read", "process.stdin.read"]
        row["digest"] = a.signature(KEY, row)
        live = fixture()
        row = live["bindings"][KEY]
        row["required_authority"] = ["fs.read", "process.stdout.write"]
        row["digest"] = a.signature(KEY, row)
        change = a.compare(live, encode(baseline), True)["changes"][KEY]
        self.assertEqual(set(change), {"required_authority"})
        self.assertEqual(
            change["required_authority"]["excess"], row["required_authority"]
        )

    def test_missing_surplus_and_contract_changes(self):
        profile = fixture()
        empty = deepcopy(profile)
        empty["bindings"].clear()
        for live, baseline, status in [
            (profile, empty, "missing"),
            (empty, profile, "surplus"),
        ]:
            result = a.compare(live, encode(baseline), True)
            self.assertEqual(result["changes"][KEY]["binding"], status)
        other = deepcopy(profile)
        row = other["bindings"][KEY]
        row["contract"]["parameters"][0]["consumes_on_failure"] = False
        row["digest"] = a.signature(KEY, row)
        delta = a.compare(profile, encode(other), True)["changes"][KEY]
        self.assertEqual(delta, {"contract": ["parameters"]})
        changed = deepcopy(profile)
        changed["module"] = "renamed"
        result = a.compare(changed, encode(profile), True)
        self.assertFalse(result["match"])
        self.assertTrue(result["module_changed"])

    def test_reject_duplicate_and_unbound_profiles(self):
        p = fixture()
        with self.assertRaisesRegex(ValueError, "duplicate key"):
            a.compare(p, b'{"authority":"none",' + encode(p)[1:], False)
        for key, value in (
            ("authority", "granted"),
            ("compiler", "/bin/forged"),
            ("schema", "future"),
        ):
            with self.subTest(key=key), self.assertRaises(ValueError):
                a.compare(p, encode(p | {key: value}), True)
        bad = deepcopy(p)
        bad["bindings"][KEY]["required_authority"].append("secrets.read")
        with self.assertRaisesRegex(ValueError, "binding digest mismatch"):
            a.compare(p, encode(bad), True)

    def test_input_rechecks(self):
        graph = GRAPH.read_bytes()
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            args = SimpleNamespace(
                compiler=Path(sys.executable),
                source=folder / "x.spx",
                baseline=folder / "base.json",
                verify=None,
                scratch=folder,
                max_bytes=a.LIMIT,
                compact=True,
            )
            args.source.write_bytes(LIFECYCLE.read_bytes())
            for drift in ("graph", "baseline", "source"):
                args.baseline.write_bytes(encode(fixture()))
                calls = 0

                def replay(compiler, source, binary):
                    nonlocal calls
                    calls += 1
                    if calls == 2:
                        if drift == "baseline":
                            args.baseline.write_bytes(b"{}")
                        if drift == "source":
                            args.source.write_bytes(b"")
                        if drift == "graph":
                            return graph + b" ", binary
                    return graph, binary

                with (
                    self.subTest(drift=drift),
                    patch.object(a.review, "compile_snapshot", replay),
                    self.assertRaisesRegex(ValueError, "drift"),
                ):
                    a.run(args)


@unittest.skipUnless(SPX, "set SPX for checked module tests")
class Live(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.source = self.work / "candidate.spx"
        self.base = self.work / "base.json"
        self.receipt = self.work / "receipt.json"

    def cli(self, *extra, exit_code=0):
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                a.__file__,
                "--compiler",
                SPX,
                "--source",
                self.source,
                "--scratch",
                self.work,
                *extra,
            ],
            capture_output=True,
            timeout=140,
        )
        self.assertEqual(proc.returncode, exit_code, proc.stderr)
        if exit_code == 2:
            self.assertEqual(proc.stdout, b"")
            self.assertIn(b"adapter review refused", proc.stderr)
        else:
            self.assertEqual(proc.stderr, b"")
            self.assertEqual(proc.stdout, encode(json.loads(proc.stdout)))
        return proc.stdout

    def test_native_callback_changes_failure_contract(self):
        self.source.write_bytes(CALLBACK.read_bytes())
        initial = self.cli()
        self.base.write_bytes(initial)
        row = json.loads(initial)["bindings"][RUST]
        self.assertTrue(row["native_rust"])
        self.assertEqual(row["required_authority"], [])
        self.assertTrue(json.loads(self.cli("--baseline", self.base))["match"])
        self.source.write_bytes(
            self.source.read_bytes().replace(
                b"calculator.callback.v1", b"calculator.callback.v2"
            )
        )
        args = ("--baseline", self.base)
        full = self.cli(*args, exit_code=1)
        short = self.cli(*args, "--compact", exit_code=1)
        self.assertLess(len(short), len(full))
        self.assertEqual(
            json.loads(short)["changes"], {RUST: {"contract": ["failure"]}}
        )
        self.receipt.write_bytes(short)
        self.assertEqual(
            short,
            self.cli(
                *args,
                "--compact",
                "--max-bytes",
                str(len(short)),
                "--verify",
                self.receipt,
                exit_code=1,
            ),
        )
        self.cli(*args, "--compact", "--max-bytes", str(len(short) - 1), exit_code=2)
        self.source.write_bytes(self.source.read_bytes() + b"\n")
        self.cli(*args, "--compact", "--verify", self.receipt, exit_code=2)

    def test_unreached_finalizer_and_hostile_baseline(self):
        self.source.write_bytes(LIFECYCLE.read_bytes())
        initial = self.cli()
        self.base.write_bytes(initial)
        self.assertEqual(self.cli("--verify", self.base), initial)
        self.source.write_bytes(
            self.source.read_bytes().replace(
                b"platform.token.release", b"platform.token.audit"
            )
        )
        args = ("--baseline", self.base, "--compact")
        delta = json.loads(self.cli(*args, exit_code=1))["changes"][KEY]
        for field in a.TOKENS:
            self.assertEqual(
                delta[field],
                dict(
                    excess=["platform.token.audit"],
                    shortfall=["platform.token.release"],
                ),
            )
        self.base.write_bytes(encode(json.loads(initial) | {"source": "/untrusted"}))
        self.cli(*args, exit_code=2)
        self.source.write_bytes(b"not checked")
        self.cli(exit_code=2)
