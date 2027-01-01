#!/usr/bin/env python3
"""Measure small native edit-to-build latency against matched C builds.

Opt-in and local. It runs compilers that already exist, builds only its own
fixtures in a private temporary directory, and prints one JSON document.
See docs/WORKFLOW-PROFILING-V1.md, "Native edit-to-build measurement".
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

SCHEMA = "benchmark.native-edit-build.v1"
PHASE_SCHEMA = "semaprax.native-build-phases.v1"
PROFILE_VARIABLE = "SEMAPRAX_NATIVE_BUILD_PROFILE"
TIMEOUT_SECONDS = 120
MAX_SAMPLES = 20

# Each fixture has one line that depends on the edit number, in both languages.
FIXTURES = {
    "print": {
        "spx": (
            "module bench.line;\n\n"
            '@id("app.main")\nfn main() -> i64\n{\n'
            '    println("edit-@EDIT@");\n    0\n}\n'
        ),
        "c": (
            "#include <stdio.h>\n\nint main(void) {\n"
            '    puts("edit-@EDIT@");\n    return 0;\n}\n'
        ),
        "expected": lambda edit: f"edit-{edit}\n",
    },
    "call": {
        "spx": (
            "module bench.call;\n\n"
            '@id("bench.combine")\nfn combine(left: i64, right: i64) -> i64\n{\n'
            "    left + right\n}\n\n"
            '@id("app.main")\nfn main() -> i64\n{\n'
            '    println("{}", combine(@EDIT@, 1000));\n    0\n}\n'
        ),
        "c": (
            "#include <inttypes.h>\n#include <stdio.h>\n\n"
            "static int64_t combine(int64_t left, int64_t right) {\n"
            "    return left + right;\n}\n\nint main(void) {\n"
            '    printf("%" PRId64 "\\n", combine(@EDIT@, 1000));\n    return 0;\n}\n'
        ),
        "expected": lambda edit: f"{edit + 1000}\n",
    },
}


class MeasurementError(Exception):
    """A result that must not be reported as a measurement."""


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def labelled(value):
    label, separator, path = value.partition("=")
    if not separator or not label or not path:
        raise argparse.ArgumentTypeError("expected LABEL=PATH")
    resolved = Path(path).resolve()
    if not resolved.is_file():
        raise argparse.ArgumentTypeError(f"no compiler at {path}")
    return label, resolved


def samples(value):
    count = int(value)
    if not 1 <= count <= MAX_SAMPLES:
        raise argparse.ArgumentTypeError(f"samples must be 1..{MAX_SAMPLES}")
    return count


def timed(command, environment):
    start = time.perf_counter_ns()
    result = subprocess.run(
        [str(part) for part in command],
        env=environment,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=TIMEOUT_SECONDS,
        check=False,
    )
    elapsed = time.perf_counter_ns() - start
    if result.returncode != 0:
        detail = (result.stderr or result.stdout).decode("utf-8", "replace")
        raise MeasurementError(f"{command[0]} exited {result.returncode}:\n{detail}")
    return elapsed, result.stdout


def read_phases(directory):
    """The report of one profiled build, refused unless it is a full partition."""
    path = directory / "phases.json"
    if not path.is_file():
        raise MeasurementError(
            "no phase report: build the --profiled compiler with "
            "--features unstable-workflow-profiling"
        )
    report = json.loads(path.read_text(encoding="utf-8"))
    if report.get("schema") != PHASE_SCHEMA or report.get("complete") is not True:
        raise MeasurementError("the phase report is incomplete or has another schema")
    if sum(report["phases_ns"].values()) != report["total_ns"]:
        raise MeasurementError("the phases do not add up to the observed total")
    arguments = report["tool"]["arguments"]
    if arguments.count("{source}") != 1 or arguments.count("{output}") != 1:
        raise MeasurementError("the recorded C compiler invocation is not replayable")
    return report


def tool_commands(program, arguments, source, objects, output):
    """The recorded one-shot command, and the same work as compile then link."""
    places = {"{source}": str(source), "{output}": str(output)}
    one_shot = [program] + [places.get(part, part) for part in arguments]
    libraries = [part for part in arguments if part.startswith("-l")]
    flags = [
        part
        for part in arguments
        if part not in ("{source}", "{output}", "-o") and part not in libraries
    ]
    compile_only = [program, *flags, "-c", str(source), "-o", str(objects)]
    threads = [part for part in flags if part == "-pthread"]
    link = [program, *threads, str(objects), "-o", str(output), *libraries]
    return one_shot, compile_only, link


def check_output(executable, expected, environment):
    """Run a fresh artifact once. A stale one prints another edit's text."""
    elapsed, stdout = timed([executable], environment)
    actual = stdout.decode("utf-8", "replace").replace("\r\n", "\n")
    if actual != expected:
        raise MeasurementError(f"stale or wrong artifact: {actual!r}, not {expected!r}")
    return elapsed


def summarize(values):
    return {
        "samples_ns": values,
        "median_ns": int(statistics.median(values)),
        "min_ns": min(values),
        "max_ns": max(values),
    }


class Campaign:
    def __init__(self, options, clang, root):
        self.options = options
        self.clang = clang
        self.root = root
        self.environment = {
            key: value for key, value in os.environ.items() if key != PROFILE_VARIABLE
        }
        self.serial = 0
        self.rows = {}
        self.emitted = {}
        self.pins = {Path(path): digest(path) for _, path in options.compiler + options.profiled}
        self.pins[Path(clang)] = digest(clang)

    def pin(self, *paths):
        for path in paths:
            path = Path(path)
            if digest(path) != self.pins[path]:
                raise MeasurementError("a compiler changed during a build")

    def fresh(self):
        self.serial += 1
        directory = self.root / f"step-{self.serial}"
        directory.mkdir()
        return directory

    def record(self, key, arm, metric, value):
        arms = self.rows.setdefault(key, {})
        arms.setdefault(arm, {}).setdefault(metric, []).append(value)

    def profiled(self, key, label, compiler, source, expected):
        directory, reports = self.fresh(), self.fresh()
        output = directory / "program.exe"
        environment = {**self.environment, PROFILE_VARIABLE: str(reports)}
        self.pin(compiler, self.clang)
        elapsed, _ = timed(
            [compiler, "build", source, "--target", "native", "--output", output],
            environment,
        )
        self.pin(compiler, self.clang)
        report = read_phases(reports)
        tool = report["tool"].get("program")
        selected = shutil.which(tool) if isinstance(tool, str) else None
        if selected is None or Path(selected).resolve() != Path(self.clang).resolve():
            raise MeasurementError("profiled compiler used a different C toolchain")
        if report["total_ns"] > elapsed:
            raise MeasurementError("phase time exceeds process time")
        arm = f"profiled:{label}"
        self.record(key, arm, "process", elapsed)
        self.record(key, arm, "outside_phases", elapsed - report["total_ns"])
        for phase, value in report["phases_ns"].items():
            self.record(key, arm, f"phase.{phase}", value)
        for stage, value in report["c_emission_stages"].items():
            self.record(key, arm, f"within_c_emission.{stage}", value["self_ns"])
        check_output(output, expected, self.environment)
        return report, (reports / "emitted.c").read_bytes()

    def semaprax(self, key, label, compiler, source, expected):
        output = self.fresh() / "program.exe"
        self.pin(compiler, self.clang)
        elapsed, _ = timed(
            [compiler, "build", source, "--target", "native", "--output", output],
            self.environment,
        )
        self.pin(compiler, self.clang)
        arm = f"semaprax:{label}"
        self.record(key, arm, "process", elapsed)
        first_run = check_output(output, expected, self.environment)
        self.record(key, arm, "first_run", first_run)

    def c_one_shot(self, key, arm, arguments, text, expected):
        directory = self.fresh()
        source, output = directory / "source.c", directory / "program.exe"
        source.write_bytes(text)
        command, _, _ = tool_commands(
            self.clang, arguments, source, directory / "source.o", output
        )
        self.pin(self.clang)
        self.record(key, arm, "process", timed(command, self.environment)[0])
        self.pin(self.clang)
        first_run = check_output(output, expected, self.environment)
        self.record(key, arm, "first_run", first_run)

    def c_split(self, key, arm, arguments, text, expected):
        directory = self.fresh()
        source, output = directory / "source.c", directory / "program.exe"
        source.write_bytes(text)
        _, compile_only, link = tool_commands(
            self.clang, arguments, source, directory / "source.o", output
        )
        self.pin(self.clang)
        self.record(key, arm, "compile", timed(compile_only, self.environment)[0])
        self.pin(self.clang)
        self.record(key, arm, "link", timed(link, self.environment)[0])
        self.pin(self.clang)
        check_output(output, expected, self.environment)

    def round(self, fixture, workload, edit, index):
        """One matched round: every arm builds the same edit of one fixture."""
        key = (fixture, workload)
        program = FIXTURES[fixture]
        expected = program["expected"](edit)
        source = self.root / f"{fixture}.spx"
        text = program["spx"].replace("@EDIT@", str(edit)).encode()
        # An unchanged round leaves the file, and so its metadata, alone.
        if workload == "unchanged":
            if source.read_bytes() != text:
                raise MeasurementError("the unchanged workload found other source")
        else:
            source.write_bytes(text)
        plain = program["c"].replace("@EDIT@", str(edit)).encode()

        normal = [
            lambda label=label, path=path: self.semaprax(
                key, label, path, source, expected
            )
            for label, path in self.options.compiler
        ]
        # The first normal build must precede the profiled one, or the latter
        # would warm the toolchain for it.
        if workload == "first":
            for run in normal:
                run()
            normal = []

        arguments = emitted = None
        for label, path in self.options.profiled:
            report, c_source = self.profiled(key, label, path, source, expected)
            if emitted is not None and (
                c_source != emitted or report["tool"]["arguments"] != arguments
            ):
                raise MeasurementError("the profiled compilers emit different C builds")
            arguments, emitted = report["tool"]["arguments"], c_source
        identity = hashlib.sha256(emitted).hexdigest()
        if self.emitted.setdefault((fixture, edit), identity) != identity:
            raise MeasurementError("unchanged source emitted different C")

        arms = normal + [
            lambda: self.c_one_shot(key, "emitted_c", arguments, emitted, expected),
            lambda: self.c_one_shot(key, "plain_c", arguments, plain, expected),
            lambda: self.c_split(key, "emitted_c_split", arguments, emitted, expected),
            lambda: self.c_split(key, "plain_c_split", arguments, plain, expected),
            lambda: self.record(
                key,
                "tool_startup",
                "process",
                timed([self.clang, "--version"], self.environment)[0],
            ),
        ]
        # Rotate, so that no arm always follows the same neighbour.
        shift = index % len(arms)
        for run in arms[shift:] + arms[:shift]:
            run()
        if source.read_bytes() != text:
            raise MeasurementError("source changed during measurement")

    def run(self):
        for fixture in FIXTURES:
            self.round(fixture, "first", 0, 0)
            for index in range(self.options.samples):
                self.round(fixture, "edit", index + 1, index)
                self.round(fixture, "unchanged", index + 1, index)

    def results(self):
        return [
            {
                "fixture": fixture,
                "workload": workload,
                "arms": {
                    arm: {name: summarize(values) for name, values in metrics.items()}
                    for arm, metrics in arms.items()
                },
                "costs": costs(arms),
            }
            for (fixture, workload), arms in self.rows.items()
        ]


def costs(arms):
    """Rank what one profiled build spends beyond the matched plain C build.

    The clang process is split: only its excess over plain C is a cost that a
    change to the emitted C could avoid.
    """

    def median(arm, metric):
        return int(statistics.median(arms[arm][metric]))

    excess = median("emitted_c", "process") - median("plain_c", "process")
    ranked = {}
    for arm in (name for name in arms if name.startswith("profiled:")):
        rows = {
            metric.removeprefix("phase."): median(arm, metric)
            for metric in arms[arm]
            if metric.startswith("phase.")
            and metric not in ("phase.tool_process", "phase.observer")
        }
        rows["outside_phases"] = median(arm, "outside_phases")
        rows["emitted_c_over_plain_c"] = excess
        ranked[arm] = [
            {"cost": name, "median_ns": value}
            for name, value in sorted(rows.items(), key=lambda row: (-row[1], row[0]))
        ]
    return ranked


def parser():
    result = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    result.add_argument(
        "--compiler",
        action="append",
        required=True,
        type=labelled,
        metavar="LABEL=PATH",
        help="ordinary semaprax binary, timed as a whole process (repeatable)",
    )
    result.add_argument(
        "--profiled",
        action="append",
        required=True,
        type=labelled,
        metavar="LABEL=PATH",
        help="binary built with unstable-workflow-profiling (repeatable)",
    )
    result.add_argument("--samples", type=samples, default=5)
    result.add_argument("--scratch", required=True, type=Path, help="existing absolute temporary parent")
    return result


def main(argv=None):
    options = parser().parse_args(argv)
    for name in ("compiler", "profiled"):
        labels = [label for label, _ in getattr(options, name)]
        if len(set(labels)) != len(labels):
            print(f"duplicate --{name} label", file=sys.stderr)
            return 2
    if not options.scratch.is_absolute() or not options.scratch.is_dir():
        print("--scratch must be an existing absolute directory", file=sys.stderr)
        return 2
    clang = shutil.which("clang")
    if clang is None:
        print("clang is not on PATH", file=sys.stderr)
        return 2
    subjects = {
        **{f"semaprax:{label}": path for label, path in options.compiler},
        **{f"profiled:{label}": path for label, path in options.profiled},
        "clang": Path(clang),
    }
    try:
        before = {name: digest(path) for name, path in subjects.items()}
        with tempfile.TemporaryDirectory(prefix="semaprax-edit-build-", dir=options.scratch) as root:
            campaign = Campaign(options, clang, Path(root).resolve())
            campaign.run()
        if {name: digest(path) for name, path in subjects.items()} != before:
            raise MeasurementError("a compiler changed during the measurement")
        version = timed([clang, "--version"], campaign.environment)[1]
    except (MeasurementError, OSError, ValueError, KeyError, TypeError, subprocess.TimeoutExpired) as error:
        print(f"measurement refused: {error}", file=sys.stderr)
        return 1
    document = {
        "schema": SCHEMA,
        "host": {"system": platform.platform(), "machine": platform.machine()},
        "clang_version": version.decode("utf-8", "replace").splitlines(),
        "subjects_sha256": before,
        "samples": options.samples,
        "results": campaign.results(),
    }
    print(json.dumps(document, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
