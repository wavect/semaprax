"""Audit captured, serial, uncolored Cargo/libtest output from the focused OPT job."""

import re
import sys
from pathlib import Path

TARGETS = {"semaprax", "projections", "offline_package", "cli_help_surface_v1"}
HEADER = re.compile(r"Running .+ \([^)]*/([a-z0-9_]+)-[a-f0-9]+(?:\.exe)?\)")
SUMMARY = re.compile(
    r"test result: ok\. (\d+) passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out; finished in .+"
)


def inventory():
    expected = {target: set() for target in TARGETS}
    for line in Path(__file__).with_name("opt-formatter-tests.txt").read_text().splitlines():
        target, name = line.split()
        if target not in expected or name in expected[target]:
            raise ValueError(f"bad OPT test entry {line}")
        expected[target].add(name)
    if not all(expected.values()):
        raise ValueError("empty OPT test target")
    return expected


def verify(lines, expected):
    finished = set()
    target = count = None
    passed = set()
    for raw in lines:
        line = raw.strip()
        if not line:
            continue
        if header := HEADER.fullmatch(line):
            name = header[1]
            if target or name in finished or name not in expected:
                raise ValueError(f"unexpected harness {name}")
            target = name
        elif start := re.fullmatch(r"running (\d+) tests?", line):
            if not target or count is not None or int(start[1]) != len(expected[target]):
                raise ValueError(f"unexpected test count for {target}: {line}")
            count = int(start[1])
        elif test := re.fullmatch(r"test (\S+) \.\.\. ok", line):
            if not count or test[1] not in expected[target] or test[1] in passed:
                raise ValueError(f"unexpected or duplicate test for {target}: {line}")
            passed.add(test[1])
        elif summary := SUMMARY.fullmatch(line):
            if not count or count != int(summary[1]) or passed != expected[target]:
                raise ValueError(f"incomplete {target}: {line}")
            finished.add(target)
            target = count = None
            passed.clear()
        elif target or line.startswith(("Running ", "running ", "test ")):
            raise ValueError(f"unrecognized result for {target}: {line}")
    if target or finished != set(expected):
        raise ValueError(f"missing completed harnesses {sorted(set(expected) - finished)}")


if __name__ == "__main__":
    tests = inventory()
    with Path(sys.argv[1]).open(encoding="utf-8") as log:
        verify(log, tests)
    print(f"Confirmed {sum(map(len, tests.values()))} named Rust tests across {len(tests)} targets")
