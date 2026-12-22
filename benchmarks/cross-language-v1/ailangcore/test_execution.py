"""Independent checks for the captured application outputs and timings."""

from copy import deepcopy
import json
from pathlib import Path
import statistics
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import execution as e  # noqa: E402

s = e.s
ARCHIVE = "e74125dc178f18408f55263e43187e792dff89e79dcbaa63f3afa461bccd8007"
TIMES = "ea8633a2465146c136cc5fdc35f2e3cfca92f230c66e26bc3cf8abe92593d7ab"


def read(name, expected):
    raw = (s.HERE / name).read_bytes()
    if s.digest(raw) != expected or s.encode(json.loads(raw)) + b"\n" != raw:
        raise ValueError("archive drift")
    return json.loads(raw)


class Execution(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = read("execution.json", ARCHIVE)
        cls.timing = read("times.json", TIMES)

    def test_driver_sdk_and_program_binding(self):
        self.assertEqual(self.data["schema"], e.SCHEMA)
        tools = self.data["tools"]
        self.assertEqual(
            (tools["sdk"], tools["original"], tools["upstream"]),
            (s.SDK_SHA, e.BENCH_PIN, s.UPSTREAM),
        )
        self.assertEqual(set(self.data["sdk"]), set(e.PAYLOADS))
        self.assertEqual(len(tools["drivers"]), 6)
        for path, h in tools["drivers"].items():
            self.assertEqual(s.pin(s.ROOT / path), h)
        self.assertEqual(
            len(
                {
                    case["artifacts"]["app.aibc1"]["sha256"]
                    for case in self.data["cases"].values()
                }
            ),
            4,
        )
        for case in self.data["cases"].values():
            self.assertEqual(set(case["artifacts"]), set(e.FILES))
            for info in case["artifacts"].values():
                self.assertGreater(info["bytes"], 0)
                self.assertRegex(info["sha256"], r"^[0-9a-f]{64}$")

    def test_source_costs(self):
        enc = {k: s.tiktoken.get_encoding(k) for k in s.ENCODINGS}
        for n in (0, 7, 64, 128):
            expected = e.programs(n)
            for ext, record in self.data["cases"][str(n)]["source"].items():
                self.assertEqual(record["text"].encode(), expected[ext])
                self.assertEqual(record["bytes"], len(expected[ext]))
                for k, codec in enc.items():
                    self.assertEqual(record[k], len(codec.encode(record["text"])))

    def test_executed_outputs_and_exit_projection(self):
        self.assertEqual(set(self.data["cases"]), {"0", "7", "64", "128"})
        for key, row in self.data["cases"].items():
            oracle = sum(range(int(key) + 1))
            self.assertEqual(row["expected"], oracle)
            self.assertEqual(
                set(row["runs"]), {"native", "web", "aiVM", "aiWasi", "aiBrowser"}
            )
            for mode, r in row["runs"].items():
                spx = mode in {"native", "web"}
                self.assertEqual(r["exit"], 0 if spx else oracle & 255)
                self.assertEqual(
                    r["stdout"],
                    f"{oracle}\n" if spx else f"Ok#ok1(type=int value={oracle})\n",
                )
                self.assertEqual(r["stderr"], "")
        routes = self.data["cases"]["64"]["launchers"]
        self.assertEqual(len(routes), 7)
        self.assertIn("RUN001", routes["upstream"]["stderr"])
        self.assertEqual(routes["adaptedModular"]["exit"], 127)
        self.assertEqual(routes["adaptedBootstrap"], routes["bytecode"])
        self.assertEqual(
            routes["adaptedBootstrap"]["stdout"],
            "Ok#ok1(type=int value=2080)\n\nOk#ok1(type=int value=32)\n",
        )

    def test_timing_order_and_dispersion(self):
        doc = self.timing
        self.assertEqual(doc["evidence"], ARCHIVE)
        self.assertEqual(doc["argument"], 64)
        self.assertEqual(doc["schema"], "semaprax.ailangcore-timing.v1")
        samples = doc["samples"]
        self.assertEqual(len(samples), 50)
        self.assertEqual(e.summarize(samples, 64), doc["stats"])
        for mode, stats in doc["stats"].items():
            offsets = [k for k, item in enumerate(samples) if item["mode"] == mode]
            self.assertEqual([k // 5 for k in offsets], list(range(10)))
            self.assertEqual(sorted(k % 5 for k in offsets), sorted(list(range(5)) * 2))
            times = [samples[k]["ns"] for k in offsets]
            m = statistics.median(times)
            self.assertEqual(stats["medianNs"], m)
            self.assertEqual(
                stats["madNs"], statistics.median([abs(t - m) for t in times])
            )
            self.assertLessEqual(stats["minNs"], m)
            self.assertGreaterEqual(stats["maxNs"], m)

    def test_reject_incomplete_reordered_or_false_results(self):
        rows = self.timing["samples"]
        for bad in [rows[:-1], list(reversed(rows[:2])) + rows[2:]]:
            with self.assertRaises(ValueError):
                e.summarize(bad, 64)
        for field, value in (
            ("ns", True),
            ("ns", -1),
            ("stdout", "32\n"),
            ("exit", 0),
            ("stderr", "partial"),
            ("mode", "unknown"),
        ):
            damaged = deepcopy(rows)
            damaged[0][field] = value
            with self.assertRaises(ValueError):
                e.summarize(damaged, 64)


class ScalarCost(unittest.TestCase):
    def test_batch_and_separate_exchanges(self):
        import scalar_cost as c

        original = read(
            "scalar_cost.json",
            "2aa6beade11d212b4e5748a0e3ce28bdd5a403cc17829e021df2cca3d9132bb1",
        )
        doc = read(
            "scalar_wide.json",
            "35f54be31f731b3dd154cb8c1fc8f0575cecbdd00cf6df08f010c428cfaa5425",
        )
        self.assertEqual(
            original["tools"]["cli"],
            "008066731eb0bf689b09a29f1717b032f074eab106171c6b93c1c17b2467c42c",
        )
        self.assertEqual(original["stats"], c.stats(original["samples"]))
        for key in ("package", "arguments", "traffic", "schema"):
            self.assertEqual(original[key], doc[key])
        self.assertEqual(doc["arguments"], list(c.ARGS))
        self.assertEqual(doc["schema"], "semaprax.ailangcore-scalar-cost.v1")
        for key, path in {
            "source": c.e.PROOF,
            "driver": Path(c.__file__),
            "cli": c.CLI,
            "study": Path(s.__file__),
            "execution": Path(e.__file__),
        }.items():
            self.assertEqual(s.pin(path), doc["tools"][key])
        for route in ("separate", "batch"):
            self.assertEqual(doc["traffic"][route], c.traffic(route, doc["package"]))
            actual = []
            for req, res in c.exchanges(route, doc["package"]):
                stable, args = json.loads(req)
                self.assertEqual(stable, "lib.down")
                reply = json.loads(res)
                self.assertEqual(reply["request"], "sha256:" + s.digest(req))
                for (n,), out in zip(args, reply["results"], strict=True):
                    self.assertEqual(int(out), int(n) * (int(n) + 1) // 2)
                    actual.append(int(n))
            self.assertEqual(actual, doc["arguments"])
        self.assertEqual(doc["stats"], c.stats(doc["samples"]))
        for key, value in (("route", "batch"), ("ns", []), ("ns", [-1] * 12)):
            corrupt = deepcopy(doc["samples"])
            corrupt[0][key] = value
            with self.assertRaises(ValueError):
                c.stats(corrupt)
