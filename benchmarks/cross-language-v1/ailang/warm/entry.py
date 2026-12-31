"""Use the same monotonic clock in the parent and at C main entry."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import time

SOURCE = r"""
#include <stdio.h>
#include <time.h>
int main(void) {
    struct timespec start;
    if (clock_gettime(CLOCK_MONOTONIC, &start)) return 1;
    printf("%lld\n", (long long)start.tv_sec * 1000000000 + start.tv_nsec);
    return 0;
}
"""


def sample(binary):
    before = time.clock_gettime_ns(time.CLOCK_MONOTONIC)
    with subprocess.Popen(
        [binary],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    ) as child:
        spawned = time.clock_gettime_ns(time.CLOCK_MONOTONIC)
        try:
            out, err = child.communicate(timeout=10)
        except BaseException:
            child.kill()
            raise
        done = time.clock_gettime_ns(time.CLOCK_MONOTONIC)
    if child.returncode or err or not out.removesuffix(b"\n").isdigit():
        raise ValueError((child.returncode, out, err))
    entry = int(out)
    if not before <= entry <= done:
        raise ValueError("clock mismatch")
    return dict(
        popen_ns=spawned - before, main_ns=entry - before, exit_ns=done - before
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--clang", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=args.scratch) as out:
        binary = Path(out) / "entry"
        subprocess.run(
            [args.clang.absolute(), "-std=c11", "-O2", "-x", "c", "-", "-o", binary],
            input=SOURCE.encode(),
            check=True,
            timeout=60,
        )
        print(json.dumps([sample(binary) for _ in range(3)], indent=2))


if __name__ == "__main__":
    main()
