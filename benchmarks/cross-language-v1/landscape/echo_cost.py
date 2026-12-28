"""Compare hosted stdout publication boundaries in fresh local processes.

Link echo_probe.rs against the chosen built semaprax rlib, then run
python3 -IB echo_cost.py --probe /absolute/echo_probe --scratch /absolute/work
Peak RSS covers the entire child, including parsing, validation and reporting.
It is neither the size of a transcript nor a runtime memory ceiling.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ECHO = HERE.parents[2] / "tests/fixtures/command-policy/echo.spx"
SAMPLES = 5
EFFECTS = ("process.args.read", "process.stdin.read", "process.stdout.write", "process.stderr.write")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def file_hash(path):
    result = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(65536), b""):
            result.update(chunk)
    return result.hexdigest()


def observe(probe, scratch, data, short):
    limit = len(data) * 2 - short
    with tempfile.TemporaryFile(dir=scratch) as src, tempfile.TemporaryFile(dir=scratch) as out:
        src.write(data)
        src.seek(0)
        actions = [(os.POSIX_SPAWN_DUP2, src.fileno(), 0),
                   (os.POSIX_SPAWN_DUP2, out.fileno(), 1)]
        argv = [str(probe), str(ECHO), str(limit)]
        pid = os.posix_spawn(argv[0], argv, os.environ, file_actions=actions)
        _, status, usage = os.wait4(pid, 0)
        require(os.waitstatus_to_exitcode(status) == 0, (argv, "probe failed", status))
        out.seek(0)
        head, sep, stdout = out.read(33000).partition(b"\n")
    require(sep and stdout == (b"" if short else data + data), (limit, "released bytes"))
    result, steps, *counts = head.decode("ascii").split()
    require(result == ("StdoutLimit" if short else "ReturnedBool(true)"), (limit, result))
    require(counts == ["0", "1", "2", "0"], (limit, counts))
    require(0 < int(steps) < 50000, (limit, steps))
    require(usage.ru_maxrss > 0, "missing child RSS")
    facts = dict(stdin_bytes=len(data), stdin_sha256=digest(data), stdout_limit=limit,
                 completed=not short, publication_failure=result if short else None,
                 status=result, steps_used=int(steps), charged=dict(zip(EFFECTS, map(int, counts))),
                 stdout_bytes=len(stdout), stdout_sha256=digest(stdout), stderr_bytes=0)
    return facts, usage.ru_maxrss


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--probe", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    require(args.probe.is_absolute() and args.scratch.is_absolute(), "use absolute paths")
    require(sys.platform in ("darwin", "linux"), "requires Darwin or Linux wait4")
    scale = 1 if sys.platform == "darwin" else 1024

    def snapshot():
        return dict(driver=file_hash(Path(__file__)), rust=file_hash(HERE / "echo_probe.rs"),
                    fixture=file_hash(ECHO), executable=file_hash(args.probe))

    files = snapshot()
    cases = {}
    order = []
    for n in (32, 16384):
        # NUL at offset zero, high bytes, and all 256 octets for the larger input.
        data = bytes((i * 131) % 256 for i in range(n))
        for i in range(SAMPLES):
            for short in ((1, 0) if i % 2 else (0, 1)):
                name = f"{n}-{'short' if short else 'exact'}"
                facts, rss = observe(args.probe, args.scratch, data, short)
                row = cases.setdefault(name, dict(facts=facts, ru_maxrss=[]))
                require(facts == row["facts"], (name, "outcome drift"))
                row["ru_maxrss"].append(rss)
                order.append(name)
        exact, short = (cases[f"{n}-{kind}"]["facts"] for kind in ("exact", "short"))
        require(exact["steps_used"] == short["steps_used"], (n, "step drift"))
    for row in cases.values():
        row["median_peak_rss_bytes"] = statistics.median(row["ru_maxrss"]) * scale
    require(files == snapshot(), "measurement inputs changed")
    print(json.dumps(dict(schema="semaprax.echo-publication.v1", platform=platform.platform(),
                          python=platform.python_version(), sha256=files, entry="line.run",
                          max_steps=50000, operation_limits=None, stderr_limit=None, total_limit=None,
                          rss_scope="whole fresh child process", ru_maxrss_bytes_per_unit=scale,
                          order=order, cases=cases), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
