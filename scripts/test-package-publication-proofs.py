#!/usr/bin/env python3
"""Required whole-module proofs for a standalone source package publication.

Set SPX to an absolute compiler path, PY to an absolute trusted Python with
z3-solver 5.5.0.0 and TMPDIR to absolute private scratch. The selected Python
and solver run with your privileges. Credentials are random, exist only in the
scratch directory and grant nothing outside it. No network, signature or hosted
service is involved. A proof covers the pure acyclic scalar functions of one
file under the compiler graph and solver assumptions, never generated code.
"""

import importlib.util
import json
import os
from pathlib import Path
import unittest

PY = os.environ.get("PY", "")
_spec = importlib.util.spec_from_file_location(
    "publication_checks_fixture",
    Path(__file__).resolve().with_name("test-package-publication-checks.py"),
)
checks = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(checks)
SPX, DIGEST, inventory = checks.SPX, checks.DIGEST, checks.inventory
PROOF = "semaprax.publish-proof.v1"
WEAKER = "without required proof"
# Two bytes packed into one word. The range holds for all 65,536 inputs.
PACKED = """module vendor.math;

@id("vendor.math.join")
fn join_bytes(low: u8, high: u8) -> i64
    ensures result >= 0 && result < 65536
{
    i64_bit_or(i64_from_u8(low), i64_shl(i64_from_u8(high), 8))
}

@id("vendor.math.main")
fn main() -> i64
    ensures result == 0
{
    0
}

@id("vendor.math.test_join")
fn test_join() -> i64
    ensures result == 0
{
    if join_bytes(1u8, 2u8) == 513 { 0 } else { 1 }
}
"""
# False at exactly one input that neither the boundary cases nor seed 7 reach.
NEEDLE = """module vendor.math;

@id("vendor.math.identity")
fn identity(value: i64) -> i64
    ensures result == value
{
    if value == 137338 { 0 } else { value }
}

@id("vendor.math.main")
fn main() -> i64
    ensures result == 0
{
    0
}

@id("vendor.math.test_identity")
fn test_identity() -> i64
    ensures result == 0
{
    if identity(7) == 7 { 0 } else { 1 }
}
"""
# The packed helper again, with no postcondition on the entry point.
UNSTATED = PACKED.replace(
    "fn main() -> i64\n    ensures result == 0\n", "fn main() -> i64\n"
)


@unittest.skipUnless(PY and Path(PY).is_absolute(), "absolute PY required")
class PackagePublicationProofs(checks.PublicationFixture):
    def prove(self, source, version="1.0.0", **kw):
        return self.tool(
            "publish", "--compiler", SPX, "--token-file", self.token,
            "--package", "vendor.math", "--version", version, "--source", source,
            "--require-proof", PY, **kw,
        )  # fmt: skip

    def sampled(self, receipt, functions):
        """One named test, with samples for every function that has `ensures`."""
        held = receipt["checks"]
        self.assertEqual(
            set(held),
            {"schema", "tests", "properties", "test_report", "property_report",
             "seed", "max_cases"},
        )  # fmt: skip
        self.assertEqual(
            (held["schema"], held["tests"], held["seed"], held["max_cases"]),
            (checks.CHECKS, 1, 7, 64),
        )
        self.assertIs(type(held["properties"]), int)
        self.assertTrue(functions <= held["properties"] <= 64 * functions, held)
        for key in ("test_report", "property_report"):
            self.assertRegex(held[key], DIGEST)
        return held

    def proved(self, receipt, functions=3):
        """A proof sits beside the checks it requires and names every function."""
        self.sampled(receipt, functions)
        proof = receipt["proof"]
        self.assertEqual(
            set(proof), {"schema", "functions", "report", "graph", "python", "solver"}
        )
        self.assertEqual(proof["schema"], PROOF)
        self.assertIs(type(proof["functions"]), int)
        self.assertEqual(proof["functions"], functions)
        for key in ("report", "graph", "python", "solver"):
            self.assertRegex(proof[key], DIGEST)
        self.assertEqual(len({proof[key] for key in ("report", "graph", "solver")}), 3)
        self.assertEqual(proof["python"], self.fingerprint(Path(PY)))
        self.assertEqual(receipt["compiler"], self.fingerprint(Path(SPX)))
        return proof

    def test_proved_package_publishes_and_a_retry_proves_the_same_record(self):
        packed = self.source("packed.spx", PACKED)
        first = self.prove(packed)
        self.assertEqual(first["status"], "published")
        self.assertEqual(first["source"], self.fingerprint(packed))
        self.proved(first)
        stored = {key: value for key, value in first.items() if key != "status"}
        self.assertEqual(json.loads(self.record().read_bytes()), stored)

        # The retry proves again and must arrive at the record already held.
        held = inventory(self.store)
        again = {**first, "status": "already-published"}
        self.assertEqual(self.prove(packed), again)
        # A weaker request returns the original and never lowers it.
        self.assertEqual(self.publish(packed), again)
        self.assertEqual(self.publish(packed, required=False), again)
        self.assertEqual(inventory(self.store), held)

        # The same bytes at another coordinate repeat the same evidence.
        second = self.prove(packed, version="1.0.1")
        self.assertEqual(second["status"], "published")
        self.assertEqual(second["checks"], first["checks"])
        self.assertEqual(second["proof"], first["proof"])
        self.assertNotEqual(second["subject"], first["subject"])

    def test_weaker_release_never_satisfies_a_required_proof(self):
        packed = self.source("packed.spx", PACKED)
        ordinary = self.publish(packed, required=False)
        self.assertEqual(ordinary["status"], "published")
        self.assertNotIn("checks", ordinary)
        sampling = self.publish(packed, version="1.0.1")
        self.assertEqual(sampling["status"], "published")
        self.sampled(sampling, functions=3)
        self.assertNotIn("proof", sampling)
        held = inventory(self.store)

        # The package would prove, but neither held release ran the solver.
        self.prove(packed, refuse=WEAKER)
        self.prove(packed, version="1.0.1", refuse=WEAKER)
        self.assertEqual(inventory(self.store), held)
        self.assertEqual(
            self.publish(packed, required=False), {**ordinary, "status": "already-published"}
        )
        self.assertEqual(
            self.publish(packed, version="1.0.1"), {**sampling, "status": "already-published"}
        )

        upgraded = self.prove(packed, version="1.0.2")
        self.assertEqual(upgraded["status"], "published")
        proof = self.proved(upgraded)
        for version in ("1.0.0", "1.0.1"):
            name = f"releases/vendor.math@{version}.json"
            self.assertEqual(self.record(version).read_bytes(), held[name])

        # A proof member written into the weaker record is not a solver run.
        forged = {key: value for key, value in sampling.items() if key != "status"}
        forged["proof"] = {**proof, "report": "sha256:" + "0" * 64}
        self.record("1.0.1").write_text(
            json.dumps(forged, sort_keys=True, separators=(",", ":")) + "\n"
        )
        held = inventory(self.store)
        self.prove(packed, version="1.0.1", refuse="existing release differs from fresh proof")
        self.assertEqual(inventory(self.store), held)

    def test_false_postcondition_missed_by_sampling_refuses(self):
        needle = self.source("needle.spx", NEEDLE)
        # The fixed sample passes, so this version shows what sampling accepts.
        sampling = self.publish(needle)
        self.assertEqual(sampling["status"], "published")
        self.sampled(sampling, functions=3)
        self.assertNotIn("proof", sampling)
        held = inventory(self.store)

        self.prove(needle, version="1.0.1", refuse="compiler refused `verify --contracts`")
        self.assertEqual(inventory(self.store), held)
        self.assertFalse(self.record("1.0.1").exists())
        # The sampled release cannot stand in for the refused proof either.
        self.prove(needle, refuse=WEAKER)
        self.assertEqual(inventory(self.store), held)

    def test_incomplete_or_mismatched_analysis_cannot_supply_a_proof(self):
        spec = importlib.util.spec_from_file_location("publisher", checks.SCRIPT)
        publisher = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(publisher)
        packed = self.source("packed.spx", PACKED)
        raw = self.spx(
            "verify", "--contracts", packed, "--solver", PY, "--scratch", self.consumer, "--full"
        ).stdout
        expected = {"vendor.math." + name: 1 for name in ("join", "main", "test_join")}

        def read(data):
            return publisher.proof_receipt(
                data, self.fingerprint(packed), self.fingerprint(Path(SPX)),
                self.fingerprint(Path(PY)), expected, publisher.Refused,
            )

        self.assertEqual(read(raw)["functions"], 3)
        for label, change in (
            ("unknown", lambda r: r.update(status="unknown")),
            ("missing function", lambda r: r["analysis"]["functions"].pop()),
            ("missing clause", lambda r: r["analysis"]["functions"][0]["obligations"].pop()),
            ("wrong graph", lambda r: r["analysis"]["input"].update(graph=r["source"])),
            ("wrong tool", lambda r: r["tools"].update(python=r["compiler"])),
            ("partial", lambda r: r["analysis"].update(scope={"excluded": ["vendor.math.join"]})),
        ):
            with self.subTest(label=label):
                report = json.loads(raw)
                change(report)
                with self.assertRaises(publisher.Refused):
                    read(publisher.encoded(report))

    def test_missing_postcondition_refuses(self):
        unstated = self.source("unstated.spx", UNSTATED)
        self.assertNotEqual(unstated.read_bytes(), self.source("packed.spx", PACKED).read_bytes())
        # Sampling skips a function without `ensures`. A proof may not.
        sampling = self.publish(unstated)
        self.assertEqual(sampling["status"], "published")
        self.sampled(sampling, functions=2)
        held = inventory(self.store)

        self.prove(unstated, version="1.0.1", refuse="requires an ensures clause on every function")
        self.assertEqual(inventory(self.store), held)
        self.assertFalse(self.record("1.0.1").exists())


if __name__ == "__main__":
    unittest.main()
