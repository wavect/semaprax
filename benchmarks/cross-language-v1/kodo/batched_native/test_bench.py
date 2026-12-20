import copy
import statistics
import unittest
import sys
import tempfile

import bench


def receipt():
    rows = []
    index = {}
    for workload, a, b in bench.PAIRS:
        for arm in (a, b):
            for count in bench.scales(workload):
                value = bench.expected(workload, count)
                row = {
                    "build": bench.build_args(arm),
                    "workload": workload,
                    "arm": arm,
                    "iterations": count,
                    "checksum": value,
                    "source_sha256": bench.sha(b"source"),
                    "binary_sha256": bench.sha(b"binary"),
                    "stdout_sha256": bench.sha(f"{value}\n".encode()),
                    "samples_ns": [],
                }
                rows.append(row)
                index[(workload, arm, count)] = row
    events = []
    for workload, a, b in bench.PAIRS:
        for count in bench.scales(workload):
            for repeat in range(bench.SAMPLES + 1):
                for arm in (a, b) if repeat % 2 == 0 else (b, a):
                    row = index[(workload, arm, count)]
                    event = {
                        "exit": 0,
                        "source_sha256": row["source_sha256"],
                        "binary_sha256": row["binary_sha256"],
                        "workload": workload,
                        "arm": arm,
                        "iterations": count,
                        "round": repeat,
                        "elapsed_ns": 100 + repeat,
                        "stdout_sha256": row["stdout_sha256"],
                    }
                    events.append(event)
                    if repeat > 0:
                        row["samples_ns"].append(event["elapsed_ns"])
    for row in rows:
        row["median_ns"] = statistics.median(row["samples_ns"])
    value = bench.expected("gcd", 250, changed=True)
    controls = [
        dict(
            arm=arm,
            build=bench.build_args(arm),
            iterations=250,
            change="return gcd + 1",
            checksum=value,
            stdout_sha256=bench.sha(f"{value}\n".encode()),
            source_sha256=bench.sha(b"changed"),
            binary_sha256=bench.sha(b"changed-binary"),
            exit=0,
        )
        for arm in ("semaprax", "kodo")
    ]
    return {
        "controls": controls,
        "schema": "semaprax.kodo-batched-native.v1",
        "rows": rows,
        "events": events,
    }


class BatchTests(unittest.TestCase):
    def test_native_observation_deadline_and_code_sensitivity(self):
        with tempfile.TemporaryDirectory() as work:
            for n in (1, 2):
                result, ns = bench.observe(
                    [sys.executable, "-I", "-B", "-c", f"print({n})"], work, 5
                )
                self.assertEqual(
                    (result.status, result.stdout, result.stderr),
                    (0, f"{n}\n".encode(), b""),
                )
                self.assertGreater(ns, 0)
            with self.assertRaises(TimeoutError):
                bench.observe(
                    [sys.executable, "-I", "-B", "-c", "import time;time.sleep(10)"],
                    work,
                    0.05,
                )

    def test_receipt_rejects_missing_changed_or_reordered_evidence(self):
        good = receipt()
        self.assertTrue(bench.validate_receipt(good))
        variants = []
        bad = copy.deepcopy(good)
        bad["controls"][0]["checksum"] += 1
        variants.append(bad)
        bad = copy.deepcopy(good)
        bad["rows"].pop()
        variants.append(bad)
        bad = copy.deepcopy(good)
        bad["rows"][0]["checksum"] = True
        variants.append(bad)
        bad = copy.deepcopy(good)
        bad["rows"][1]["samples_ns"].pop()
        variants.append(bad)
        bad = copy.deepcopy(good)
        bad["rows"][1]["samples_ns"][0] += 1
        variants.append(bad)
        bad = copy.deepcopy(good)
        bad["events"][0], bad["events"][1] = bad["events"][1], bad["events"][0]
        variants.append(bad)
        bad = copy.deepcopy(good)
        bad["events"][2]["stdout_sha256"] = bench.sha(b"wrong")
        variants.append(bad)
        for field, value in (
            ("exit", 1),
            ("source_sha256", bench.sha(b"other")),
            ("binary_sha256", bench.sha(b"changed")),
        ):
            bad = copy.deepcopy(good)
            bad["events"][1][field] = value
            variants.append(bad)
        for bad in variants:
            with self.assertRaises(ValueError):
                bench.validate_receipt(bad)

    def test_workload_oracles_vary_and_reject_invalid(self):
        for workload, _, _ in bench.PAIRS:
            self.assertEqual(bench.expected(workload, 0), 0)
            self.assertNotEqual(
                bench.expected(workload, 250), bench.expected(workload, 2500)
            )
        for bad in (True, -1, 2001):
            with self.assertRaises(ValueError):
                bench.expected("fib", bad)

    def test_entrypoint_replacement_refuses_ambiguous_shape(self):
        fixture = (bench.PARENT / "v008.spx").read_bytes()
        new = bench.spx_source(fixture, "gcd", 250)
        self.assertIn(b"while i < 250", new)
        self.assertIn(b"gcd(832040 + i % 11, 514229 + i % 7)", new)
        with self.assertRaises(ValueError):
            bench.spx_source(fixture + b'@id("app.main")\n', "gcd", 250)


if __name__ == "__main__":
    unittest.main()
