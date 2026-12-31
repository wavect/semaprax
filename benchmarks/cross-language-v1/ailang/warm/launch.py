"""Time first and repeat launches of trivial macOS executables on one volume."""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import selectors
import subprocess
import tempfile
import time


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def run(argv, expected):
    # A single small write is the entire task. Time Popen separately to bound
    # how much of the delay can possibly be removed by optimizing that task.
    begin = time.monotonic_ns()
    with subprocess.Popen(
        argv,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
    ) as child:
        spawned = time.monotonic_ns()
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(child.stdout, selectors.EVENT_READ)
                if not selector.select(10):
                    raise TimeoutError("missing ready marker")
                first = child.stdout.read(1)
                marker = time.monotonic_ns()
            rest, err = child.communicate(timeout=10)
            done = time.monotonic_ns()
        except BaseException:
            child.kill()
            raise
        if child.returncode or err or first + rest != expected:
            raise ValueError((argv, child.returncode, err[:500], first + rest))
    return dict(
        popen_ns=spawned - begin, first_byte_ns=marker - begin, exit_ns=done - begin
    )


def measure(compiler, clang, root, number):
    text = f"ready-{number}"
    want = (text + "\n").encode()
    src = root / "probe.spx"
    c = root / "probe.c"
    src.write_text(
        f'module probe;\n\n@id("probe.main")\nfn main() -> i64\n{{\n    println("{text}");\n    0\n}}\n'
    )
    c.write_text(
        f'#include <stdio.h>\nint main(void) {{ return puts("{text}") < 0; }}\n'
    )
    lanes = {
        "native": (src, [compiler, "build", src, "--target", "native", "-o"]),
        "clang": (c, [clang, "-std=c11", "-O2", c, "-o"]),
    }
    result = {}
    for lane in list(lanes) if number % 2 else list(reversed(lanes)):
        source, command = lanes[lane]
        binary = root / f"{lane}-{number}"
        initial = digest(source)
        begin = time.monotonic_ns()
        subprocess.run(
            [*command, binary],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            check=True,
            timeout=60,
        )
        elapsed = time.monotonic_ns() - begin
        artifact = digest(binary)
        samples = []
        for _ in range(3):
            if digest(source) != initial or digest(binary) != artifact:
                raise ValueError("fixture changed")
            samples.append(run([binary], want))
        result[lane] = dict(
            build_ns=elapsed, source=initial, binary=artifact, samples=samples
        )
    result["run"] = run([compiler, "run", src], want)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--clang", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    compiler = args.compiler.resolve(strict=True)
    clang = args.clang.absolute()
    identity = digest(compiler), digest(clang)
    with tempfile.TemporaryDirectory(dir=args.scratch) as out:
        cases = {k: measure(compiler, clang, Path(out), k) for k in (41, 42, 43)}
    if (digest(compiler), digest(clang)) != identity:
        raise ValueError("tool drift")
    print(
        json.dumps(
            dict(
                compiler=identity[0],
                clang=identity[1],
                machine=platform.machine(),
                release=platform.release(),
                cases=cases,
            ),
            sort_keys=True,
            indent=2,
        )
    )


if __name__ == "__main__":
    main()
