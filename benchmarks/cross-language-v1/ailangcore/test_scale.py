"""Offline checks for the two local scale captures."""

from copy import deepcopy
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import scale as x  # noqa: E402
import scale_timing as timing  # noqa: E402

s, vm, root = x.s, x.vm, x.ROOT
PAIR = "2daa27c6f86e4ed3cde67f44eb36a9e97334db67ca654ae3dc14f91e133d7e04"


class Scale(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = json.loads((root / "scale.json").read_bytes())
        cls.ai = json.loads((root / "scale_vm.json").read_bytes())

    def test_artifacts(self):
        for file, pin, row in [
            ("scale.json", PAIR, self.data),
            ("scale_vm.json", x.SDK_CAPTURE, self.ai),
        ]:
            self.assertEqual(s.pin(root / file), pin)
            self.assertEqual((root / file).read_bytes(), s.encode(row) + bytes([10]))
            for name, digest in row["tools"]["drivers"].items():
                self.assertEqual(s.pin(root / name), digest, name)
        self.assertNotEqual(
            self.data["tools"]["baseline"], self.data["tools"]["compiler"]
        )
        self.assertEqual(self.ai["tools"]["upstream"], s.UPSTREAM)
        self.assertEqual(self.ai["tools"]["sdk"], s.SDK_SHA)

    def test_sdk_answers_and_limits(self):
        self.assertEqual(set(self.ai["cases"]), set(map(str, vm.SIZES)))
        for n in vm.SIZES:
            record = self.ai["cases"][str(n)]
            self.assertEqual(record["build"], vm.m.BUILD)
            self.assertEqual(record["mapOpcodes"], [82, 83, 84, 85, 87])
            self.assertEqual(vm.reference(n), n)
            runs = record["runs"]
            self.assertEqual(set(runs), set(vm.m.MODES))
            for host in vm.m.MODES:
                if n == 100000 and host == "emscripten":
                    self.assertEqual(
                        (
                            runs[host]["exit"],
                            runs[host]["diagnostic"],
                            runs[host]["stdout"],
                        ),
                        (1, "Aborted(OOM)", ""),
                    )
                    self.assertRegex(runs[host]["normalizedStderr"], r"^[0-9a-f]{64}$")
                elif n == 100000 and host == "wasi":
                    self.assertEqual(
                        runs[host], dict(exit=3, stdout="", stderr=vm.LIMIT)
                    )
                else:
                    self.assertEqual(
                        runs[host], dict(exit=n % 256, stdout=x.e.ai(n), stderr="")
                    )

    def test_costs(self):
        enc = {k: s.tiktoken.get_encoding(k) for k in s.ENCODINGS}
        for n in vm.SIZES:
            self.assertEqual(
                s.costs(vm.source(n, "aos"), enc), self.ai["cases"][str(n)]["source"]
            )
            self.assertEqual(
                s.costs(vm.source(n, "spx"), enc),
                self.data["cases"][f"string:{n}"]["source"],
            )
        self.assertEqual(
            self.ai["library"], {"bytes": 1271, "o200k_base": 325, "cl100k_base": 319}
        )
        with self.assertRaises(ValueError):
            vm.source(0, "spx")

    def test_rank_and_relocation_counts(self):
        self.assertEqual(
            set(self.data["cases"]), {f"{order}:{n}" for order, n in x.cases()}
        )
        for order, n in x.cases():
            row = self.data["cases"][f"{order}:{n}"]
            x.validate(order, n, row)
            if order == "mixed":
                # For a permutation, total right shifts equal its inversion count.
                ranks = [i * 7919 % n for i in range(n)]
                self.assertEqual(len(set(ranks)), n)
                self.assertLess(
                    row["after"]["work"]["shifts"], row["before"]["work"]["shifts"]
                )
            else:
                self.assertEqual(row["after"]["work"]["shifts"], 0)
                self.assertLess(row["after"]["work"]["growth"], 2 * n)
                if order == "ordered":
                    self.assertEqual(row["after"]["work"]["growth"], 0)
        self.assertEqual(x.movement("string", 100000), (2499950000, 0, 131064))

    def test_mutated_observations(self):
        row = self.data["cases"]["reverse:10000"]
        for field in ("growth", "shifts", "writes", "reads", "value", "comparisons"):
            changed = deepcopy(row)
            changed["after"]["work"][field] = -1
            with self.assertRaises(ValueError):
                x.validate("reverse", 10000, changed)
        for field in ("interpreter", "native", "graph", "artifacts"):
            changed = deepcopy(row)
            if field == "artifacts":
                changed["after"][field]["web/app.wasm"]["bytes"] += 1
            else:
                changed["after"][field] = None
            with self.assertRaises(ValueError):
                x.validate("reverse", 10000, changed)

    def test_process_samples(self):
        for name in ("scale_times.json", "scale_pilot.json"):
            report = json.loads((root / name).read_bytes())
            self.assertEqual(report["samples"], 10)
            self.assertEqual(report["vmCapture"], x.SDK_CAPTURE)
            if name == "scale_times.json":
                self.assertEqual(report["driver"], s.pin(root / "scale_timing.py"))
                self.assertEqual(report["compilerCapture"], PAIR)
            self.assertEqual(
                set(report["cases"]),
                {"reverse:10000", "mixed:10000", "ordered:10000", "string:100000"},
            )
            for case, row in report["cases"].items():
                hosts = {"after-native", "before-native", "after-web", "before-web"}
                if case == "string:100000":
                    hosts.add("nativeVM")
                self.assertEqual(set(row), hosts)
                for data in row.values():
                    self.assertEqual(timing.summary(data["ns"]), data)
                schedule = list(timing.schedules(sorted(hosts)))
                for a, b in zip(schedule[::2], schedule[1::2], strict=True):
                    self.assertEqual(a, b[::-1])
        with self.assertRaises(ValueError):
            timing.summary([1] * 9)
        with self.assertRaises(ValueError):
            timing.summary([1] * 9 + [0])

    def test_warm_samples(self):
        record = json.loads((root / "rank_calls.json").read_bytes())
        self.assertEqual(record["unit"], "ns")
        self.assertEqual(record["warmup"], 10)
        self.assertEqual(set(record["trials"]), set(x.ORDERS))
        for trial in record["trials"].values():
            self.assertEqual(set(trial), {"before", "after"})
            for times in trial.values():
                self.assertEqual(len(times), 40)
                self.assertTrue(all(type(v) is int and v > 0 for v in times))

    def test_traversal_and_rotation(self):
        self.assertEqual(x.rotation(), 523281986)
        for name, value in [("rotate", 523281986), ("range_index", 9999799995)]:
            for host in ("interpreter", "native", "web"):
                self.assertEqual(
                    self.data["controls"][name][host],
                    dict(stdout=str(value) + chr(10), stderr="", exit=0),
                )
        limit = self.data["limit"]
        self.assertEqual(limit["interpreter"]["status"]["code"], 3)
        self.assertIn("semaprax.map.v2/3", limit["native"]["stderr"])
        self.assertIn("semaprax.map.v2/3", limit["web"]["stdout"])


if __name__ == "__main__":
    unittest.main()
