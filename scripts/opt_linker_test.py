"""Run only the private shared-entry regression on a monitored Linux runner."""

import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile

TEST = "workspace_graph::tests::shared_project_entry_matches_independent_links_and_refusals"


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


def check_output(output):
    passed = [
        line
        for line in output.splitlines()
        if line.startswith("test ") and " ... " in line
    ]
    if (
        passed != [f"test {TEST} ... ok"]
        or len(
            re.findall(
                r"^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out;",
                output,
                re.M,
            )
        )
        != 1
    ):
        raise RuntimeError("expected exactly one passing private linker test")


def main():
    low, baseline = memory()
    if low < 1024 * 1024:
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
                TEST,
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
                if available < 768 * 1024 or swap > baseline:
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
        check_output(output)


if __name__ == "__main__":
    main()
