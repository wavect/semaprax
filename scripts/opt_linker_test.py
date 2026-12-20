"""Run exact private linker and emitter regressions on a monitored Linux runner."""

import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile

TEST = "workspace_graph::tests::shared_project_entry_matches_independent_links_and_refusals"


EMISSION = "codegen::native_emit::emission::validation_reuse_tests::ordinary_route_matches_complete_previous_emission_and_removes_one_validation"
COMMAND = "codegen::native_command_io::command_runner_budget_is_opt_in"
MAX_SWAP_GROWTH_KIB = 48 * 1024


def pressure():
    # Linux PSI "some" measures time lost to stalled memory allocations.
    path = Path("/proc/pressure/memory")
    if not path.is_file():
        return False
    fields = path.read_text().splitlines()[0].split()
    if fields[0] != "some" or not fields[1].startswith("avg10="):
        raise RuntimeError("unrecognized memory pressure observation")
    return float(fields[1].split("=")[1]) >= 1


def memory():
    fields = {}
    for line in Path("/proc/meminfo").read_text().splitlines():
        key, value = line.split(":", 1)
        fields[key] = int(value.split()[0])
    available = fields["MemAvailable"]
    group = Path("/sys/fs/cgroup")
    limit = group / "memory.max"
    if limit.is_file() and (raw := limit.read_text().strip()) != "max":
        used = int((group / "memory.current").read_text())
        stats = dict(
            line.split() for line in (group / "memory.stat").read_text().splitlines()
        )
        available = min(
            available, (int(raw) - used + int(stats["inactive_file"])) // 1024
        )
    return available, fields["SwapTotal"] - fields["SwapFree"]


def check_output(output, test=TEST):
    passed = [
        line
        for line in output.splitlines()
        if line.startswith("test ") and " ... " in line
    ]
    if (
        passed != [f"test {test} ... ok"]
        or len(
            re.findall(
                r"^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out;",
                output,
                re.M,
            )
        )
        != 1
    ):
        raise RuntimeError("expected exactly one passing focused test")


def run(test):
    low, baseline = memory()
    if low < 1024 * 1024 or pressure():
        raise RuntimeError("insufficient initial memory headroom")
    print(f"Initial available {low} KiB, swap used {baseline} KiB", flush=True)
    with tempfile.TemporaryFile() as log:
        proc = subprocess.Popen(
            [
                "cargo",
                "test",
                "--offline",
                "--locked",
                "-j1",
                "-p",
                "semaprax",
                "--lib",
                test,
                "--",
                "--exact",
                "--test-threads=1",
                "--format=pretty",
            ],
            stdout=log,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
        try:
            while proc.poll() is None:
                available, swap = memory()
                low = min(low, available)
                if (
                    available < 768 * 1024
                    or swap > baseline + MAX_SWAP_GROWTH_KIB
                    or pressure()
                ):
                    raise RuntimeError(
                        f"pressure stop, available {available} KiB and swap used {swap} KiB"
                    )
                try:
                    proc.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    continue
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGTERM)
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    os.killpg(proc.pid, signal.SIGKILL)
                    proc.wait()
            print(
                f"Minimum sampled available {low} KiB, final swap used {memory()[1]} KiB"
            )
            size = log.tell()
            log.seek(max(0, size - 65536))
            output = log.read().decode("utf-8", errors="replace")
            print(output[-4000:])
        if proc.returncode:
            raise SystemExit(proc.returncode)
        check_output(output, test)


def main():
    for test in (TEST, COMMAND, EMISSION):
        run(test)


if __name__ == "__main__":
    main()
