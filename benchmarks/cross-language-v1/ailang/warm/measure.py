"""POSIX comparison of startup, first result, then six more in-process calls."""

import argparse
import json
import os
from pathlib import Path
import platform
import selectors
import signal
import statistics
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build import CASES, HERE, digest  # noqa: E402


def oracle(name, seed):
    if name == "scan":
        text = "aé|日🙂|z\n" * (4096 + seed)
        return sum(len(row.split("|")) for row in text.splitlines())
    if name == "records":
        return sum(
            (i % 113) * (i % 547)
            for i in range(8192 + seed)
            if i % 5 and 1 <= i % 113 <= 100 and i % 547 >= 20
        )
    if name != "lists":
        raise ValueError(name)
    pairs = (4096 + seed) // 2
    return pairs * (pairs + 1)


def capture(args, want, *, env=None):
    # Collect writes, never divide a coalesced read into synthetic timings.
    start = time.monotonic_ns()
    deadline = start + 30_000_000_000
    child = subprocess.Popen(
        args,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
        start_new_session=True,
        cwd=HERE,
        env=env,
    )
    out, err = bytearray(), bytearray()
    stamps = []

    def remaining():
        seconds = (deadline - time.monotonic_ns()) / 1e9
        if seconds <= 0:
            raise TimeoutError("program exceeded 30 seconds")
        return seconds

    try:
        with selectors.DefaultSelector() as selector:
            selector.register(child.stdout, selectors.EVENT_READ, out)
            selector.register(child.stderr, selectors.EVENT_READ, err)
            while selector.get_map():
                for key, _ in selector.select(remaining()):
                    data = os.read(key.fd, 4096)
                    observed = time.monotonic_ns() - start
                    if not data:
                        selector.unregister(key.fileobj)
                        continue
                    key.data.extend(data)
                    if len(out) + len(err) > 16384:
                        raise ValueError("unexpected output volume")
                    if key.data is out:
                        stamps.extend([observed] * data.count(b"\n"))
        while True:
            pid, status, usage = os.wait4(child.pid, os.WNOHANG)
            if pid:
                child.returncode = os.waitstatus_to_exitcode(status)
                break
            time.sleep(min(0.001, remaining()))
    finally:
        if child.returncode is None:
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            child.wait()
        child.stdout.close()
        child.stderr.close()
    if child.returncode or err or out != want:
        raise ValueError(
            (args, child.returncode, bytes(err[:800]), bytes(out[:220]), want)
        )
    return dict(
        lines_ns=stamps,
        peak_rss_bytes=usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024),
        cpu_us=round((usage.ru_utime + usage.ru_stime) * 1e6),
    )


def report(rows):
    first = [r["lines_ns"][0] for r in rows]
    single = []
    warm = []
    for row in rows:
        ready, one, two, *_, end = row["lines_ns"]
        if ready != one:
            single.append(one - ready)
        if one != two:
            warm.append((end - one) / 6)
    return dict(
        startup_ns=statistics.median(first),
        first_result_ns=statistics.median(single) if single else None,
        warm_per_call_ns=statistics.median(warm) if warm else None,
        usable_warm_windows=len(warm),
        peak_rss_bytes=max(r["peak_rss_bytes"] for r in rows),
        samples=rows,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ailang", type=Path, required=True)
    parser.add_argument("--runs", type=int, choices=range(1, 7), default=3)
    parser.add_argument("--case", choices=CASES, action="append")
    args = parser.parse_args()
    tool = args.ailang.resolve(strict=True)
    identity = digest(tool)
    env = subprocess.run(
        [tool, "--version"], capture_output=True, check=True, timeout=10
    )
    results = dict(
        ailang=identity,
        version=(env.stdout + env.stderr).decode().splitlines()[:3],
        os=platform.system(),
        machine=platform.machine(),
        release=platform.release(),
        gomaxprocs=os.getenv("GOMAXPROCS"),
        cases={},
    )
    for name in args.case or CASES:
        native = HERE / name
        ail = HERE / (name + ".ail")
        spx = HERE / (name + ".spx")
        build = json.loads((HERE / (name + ".build.json")).read_bytes())
        sources = [digest(p) for p in (native, spx, ail)]
        if sources[:2] != [build["binary"], build["source"]]:
            raise ValueError("unmatched native binary")
        commands = {
            "native": [native],
            "ailang": [tool, "run", "--caps", "IO", "--entry", "main", ail.name],
        }
        want = [oracle(name, k) for k in range(7)]
        expected = ("ready\n" + "".join(str(k) + "\n" for k in want)).encode()
        samples = {key: [] for key in commands}
        for run in range(args.runs):
            order = list(commands) if run % 2 == 0 else list(reversed(commands))
            for key in order:
                samples[key].append(capture(commands[key], expected))
        if (
            sources != [digest(p) for p in (native, spx, ail)]
            or digest(tool) != identity
        ):
            raise ValueError("input drift")
        results["cases"][name] = dict(
            build=build,
            ailang_source=sources[2],
            expected=want,
            **{k: report(v) for k, v in samples.items()},
        )
    print(json.dumps(results, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
