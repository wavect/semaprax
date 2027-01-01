"""Offline checks for the native edit-to-build measurement. Runs no compiler."""

import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure_native_edit_build as measure  # noqa: E402


def report(**changes):
    value = {
        "schema": measure.PHASE_SCHEMA,
        "complete": True,
        "total_ns": 5,
        "phases_ns": {"frontend": 2, "tool_process": 3},
        "tool": {"arguments": ["-O2", "{source}", "-o", "{output}"]},
    }
    value.update(changes)
    return value


class NativeEditBuild(unittest.TestCase):
    def read(self, value):
        with tempfile.TemporaryDirectory() as root:
            if value is not None:
                (Path(root) / "phases.json").write_text(json.dumps(value))
            return measure.read_phases(Path(root))

    def test_only_a_complete_partition_is_a_measurement(self):
        self.assertEqual(self.read(report())["total_ns"], 5)
        for value in (
            None,
            report(complete=False),
            report(schema="other"),
            report(total_ns=6),
            report(tool={"arguments": ["-O2"]}),
        ):
            with self.subTest(value=value):
                with self.assertRaises(measure.MeasurementError):
                    self.read(value)

    def test_split_build_keeps_the_recorded_flags(self):
        one_shot, compile_only, link = measure.tool_commands(
            "clang",
            ["-O2", "-Werror", "-pthread", "{source}", "-o", "{output}", "-lcurl"],
            "s.c",
            "s.o",
            "out",
        )
        self.assertEqual(
            one_shot,
            "clang -O2 -Werror -pthread s.c -o out -lcurl".split(),
        )
        self.assertEqual(
            compile_only, "clang -O2 -Werror -pthread -c s.c -o s.o".split()
        )
        self.assertEqual(link, "clang -pthread s.o -o out -lcurl".split())

    def test_an_artifact_of_another_edit_is_refused(self):
        with tempfile.TemporaryDirectory() as root:
            program = Path(root) / "program"
            program.write_text("#!/bin/sh\necho edit-1\n")
            program.chmod(0o755)
            self.assertGreater(measure.check_output(program, "edit-1\n", None), 0)
            with self.assertRaisesRegex(measure.MeasurementError, "stale"):
                measure.check_output(program, "edit-2\n", None)

    def test_each_edit_changes_exactly_one_line_and_the_output(self):
        for name, fixture in measure.FIXTURES.items():
            self.assertNotEqual(fixture["expected"](1), fixture["expected"](2))
            for language in ("spx", "c"):
                with self.subTest(fixture=name, language=language):
                    self.assertEqual(fixture[language].count("@EDIT@"), 1)

    def test_dev_options_select_the_cli_flag_and_keep_their_own_arms(self):
        with tempfile.NamedTemporaryFile() as binary:
            value = f"a={binary.name}"
            base = ["--compiler", value, "--profiled", value, "--scratch", "/"]
            plain = measure.parser().parse_args(base)
            both = measure.parser().parse_args(
                base + ["--dev-compiler", value, "--dev-profiled", value]
            )
        for kind in ("compiler", "profiled"):
            self.assertEqual([row[0] for row in measure.selected(plain, kind)], [False])
            self.assertEqual([row[0] for row in measure.selected(both, kind)], [False, True])
        self.assertNotIn("--dev", measure.BUILD_OPTIONS[False])
        self.assertIn("--dev", measure.BUILD_OPTIONS[True])
        self.assertEqual(measure.arm_name("semaprax", False, "a"), "semaprax:a")
        self.assertEqual(measure.arm_name("semaprax", True, "a"), "semaprax-dev:a")

    def test_the_recorded_clang_level_must_match_the_option(self):
        measure.check_optimization(["-O2", "-Wall"], False)
        measure.check_optimization(["-O0", "-Wall"], True)
        for arguments, dev in ((["-O2"], True), (["-O0"], False), ([], True), (["-O0", "-O2"], True)):
            with self.subTest(arguments=arguments, dev=dev):
                with self.assertRaises(measure.MeasurementError):
                    measure.check_optimization(arguments, dev)

    def test_dev_costs_use_plain_c_at_the_same_level(self):
        ranked = measure.costs(
            {
                "emitted_c": {"process": [90]},
                "plain_c": {"process": [50]},
                "emitted_c_dev": {"process": [60]},
                "plain_c_dev": {"process": [45]},
                "profiled:a": {"outside_phases": [1]},
                "profiled-dev:a": {"outside_phases": [1]},
            }
        )
        self.assertEqual(ranked["profiled:a"][0]["median_ns"], 40)
        self.assertEqual(ranked["profiled-dev:a"][0]["median_ns"], 15)

    def test_costs_separate_the_shared_c_toolchain_from_its_excess(self):
        ranked = measure.costs(
            {
                "emitted_c": {"process": [90]},
                "plain_c": {"process": [50]},
                "profiled:dev": {
                    "phase.verification": [10],
                    "phase.tool_process": [95],
                    "outside_phases": [20],
                },
            }
        )["profiled:dev"]
        self.assertEqual(
            [(row["cost"], row["median_ns"]) for row in ranked],
            [
                ("emitted_c_over_plain_c", 40),
                ("outside_phases", 20),
                ("verification", 10),
            ],
        )


if __name__ == "__main__":
    unittest.main()
