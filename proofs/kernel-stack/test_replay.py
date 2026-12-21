"""Run with SPX, NODE and LEAN set to absolute executables."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import replay as r  # noqa: E402


class Evidence(unittest.TestCase):
    def test_graph_strings_never_become_lean_expressions(self):
        for invalid in ['x")\n#eval "oops', "a b", "foo\\", "", None]:
            with self.assertRaises(ValueError):
                r.spelling(invalid)
        with self.assertRaises(ValueError):
            json.loads('{"id":1,"id":2}', object_pairs_hook=r.unique)
        for out in [{"value": "0) --"}, {"value": 1}, {"status": {"code": True}}]:
            with self.assertRaises(ValueError):
                r.proof(0, [], 0, b"", out, (0, 1), b"", {})

    def test_axiom_allowlist(self):
        names = [
            "KernelStack." + n
            for n in (
                "subst_cons",
                "call_lift",
                "call_fault",
                "source_steps",
                "simulate",
                "simulateArgs",
                "validated",
                "eventual",
                "run_unique",
                "eval_unique",
                "agree",
            )
        ]
        names += ["StackCase0." + n for n in ["correct", "refused", "drift"]]
        text = b"".join(
            f"'{name}' depends on axioms: [propext]\n".encode() for name in names
        )
        self.assertEqual(list(r.audit(text, 1)), names)
        for bad in (
            text + text,
            text.replace(b"propext", b"sorryAx"),
            text.replace(b"propext", b"Lean.ofReduceBool"),
            text.split(b"'StackCase0.drift'")[0],
            text + b"warning: stale\n",
        ):
            with self.assertRaises(ValueError):
                r.audit(bad, 1)


@unittest.skipUnless(
    all(os.getenv(k) for k in ("SPX", "NODE", "LEAN")), "needs live tools"
)
class Live(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.compiler, self.node, self.lean = (
            Path(os.environ[k]) for k in ("SPX", "NODE", "LEAN")
        )

    def compile(self, source, tag):
        work = self.work / tag
        work.mkdir()
        (work / "case.spx").write_bytes(source)
        r.run(work, self.compiler, "build", "case.spx", "--target", "wasm", "-o", "web")
        return work / "web/app.wasm"

    def test_depth_guard_boundary(self):
        template = (r.HERE / "cases/countdown.spx").read_bytes()
        for n in (253, 254, 255):
            # One main frame, n + 1 countdown frames.
            path = self.compile(
                template.replace(b"count(6,", f"count({n},".encode()), str(n)
            )
            observed = r.artifacts.observe(self.node, self.work, path)
            if n == 255:
                self.assertEqual(
                    observed,
                    {
                        "status": {
                            "schema": "semaprax.status.v1",
                            "domain_id": "semaprax.runtime.v1",
                            "code": 1,
                        }
                    },
                )
            else:
                self.assertEqual(observed, {"value": str(n * (n + 1) // 2)})

    def test_kernel_rejects_substituted_source_module_and_status(self):
        source = (r.HERE / "cases/entry.spx").read_bytes()
        self.artifact = None
        chunk, row = r.build(self, self.work, 0, source)
        self.assertEqual(row["outcome"], {"value": "18"})
        module = self.work / "0/web/app.wasm"
        raw = module.read_bytes()
        # Both exports target functions of the right type. Redirect only
        # the reset wrapper and validate the changed binary independently.
        self.assertEqual(raw[-2:], bytes([8, 11]))
        changed = raw[:-2] + bytes([7, 11])
        self.assertEqual(r.artifacts.main_index(changed), 0)
        module.write_bytes(changed)
        r.run(
            self.work,
            self.node,
            "-e",
            "new WebAssembly.Module(require('node:fs').readFileSync(process.argv[1]))",
            module,
        )
        mutations = [
            (r.array(source), r.array(source.replace(b"other()", b"renamed()"))),
            (r.array(raw), r.array(changed)),
            (".inr (.i (18))", ".inl 4"),
        ]
        for original, replacement in mutations:
            self.assertEqual(chunk.count(original.encode()), 1)
            chunk = chunk.replace(original.encode(), replacement.encode())
        text = b"\n".join([*map(r.read, r.PARTS), chunk])
        proof = self.work / "Tampered.lean"
        proof.write_bytes(text)
        proc = subprocess.run(
            [self.lean, "-j1", proof.name],
            cwd=self.work,
            capture_output=True,
            timeout=140,
        )
        self.assertNotEqual(proc.returncode, 0)
        log = proc.stdout + proc.stderr
        self.assertEqual(log.count(b"\nis false\n"), 4)
        for theorem in ("printed", "emitted", "evaluated", "ran"):
            number = next(
                i
                for i, line in enumerate(text.splitlines(), 1)
                if line.startswith(f"theorem {theorem} :".encode())
                and b"by decide" in line
            )
            self.assertRegex(
                log,
                rf"Tampered\.lean:{number}:\d+: error: Tactic `decide` proved that the proposition".encode(),
            )

    def test_wrong_entry_and_stale_receipt_release_nothing(self):
        source = r.HERE / "cases/entry.spx"
        path = self.compile(source.read_bytes(), "entry")
        raw = path.read_bytes()
        self.assertEqual(r.artifacts.main_index(raw), 1)
        self.assertEqual(raw[-2:], bytes([8, 11]))
        changed = raw[:-2] + bytes([7, 11])
        self.assertEqual(r.artifacts.main_index(changed), 0)
        base = [
            sys.executable,
            "-I",
            "-B",
            r.HERE / "replay.py",
            "--compiler",
            self.compiler,
            "--node",
            self.node,
            "--lean",
            self.lean,
            "--scratch",
            self.work,
            "--source",
            source,
            "--artifact",
            path,
        ]
        receipt = self.work / "receipt"
        receipt.write_bytes(b"{}\n")
        for data, reason in [(changed, b"artifact differs"), (raw, b"stale receipt")]:
            path.write_bytes(data)
            p = subprocess.run(
                [*base, "--verify", receipt], capture_output=True, timeout=140
            )
            self.assertNotEqual(p.returncode, 0)
            self.assertEqual(p.stdout, b"")
            self.assertIn(reason, p.stderr)
            self.assertEqual(receipt.read_bytes(), b"{}\n")


if __name__ == "__main__":
    unittest.main()
