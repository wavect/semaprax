"""Measure interactive feedback for 32 successive distinct source states."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import select
import statistics
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "rename", HERE.parent / "rename/measure.py"
)
r = importlib.util.module_from_spec(spec)
spec.loader.exec_module(r)
m = r.m
require = m.require
COUNT = 32
PREFIXES = range(1, COUNT + 1)


def history(language):
    states = [
        r.source(language, 32, f"score{i}", "1" if i % 2 == 0 else "true")
        for i in range(COUNT)
    ]
    require(len(set(states)) == COUNT, "duplicate states")
    plan = r.resident.encode(
        [
            m.sha(states[0]),
            *[[r.edits.client.patch(a, b)[1:]] for a, b in zip(states, states[1:])],
        ]
    )
    actual, frames = r.resident.prepare(states[0], plan)
    require(actual == states and len(frames) == COUNT, "candidate mismatch")
    return states, frames


def compare(actual, expected):
    require(
        len(actual) == len(expected) == COUNT and all(expected) and actual == expected,
        "changed or incomplete response history",
    )


def baseline(compiler, work, env, states):
    full, brief = [], []
    for i, data in enumerate(states):
        rc, a, _ = m.cold(
            [str(compiler), "check", "--batch-json"], work, env, m.wire([data.decode()])
        )
        rc2, b, _ = m.cold([str(compiler), "check", "--brief-json"], work, env, data)
        require(
            rc
            == rc2
            == i % 2
            == r.resident.full_line(a, data)
            == r.resident.brief_line(b),
            "independent status drift",
        )
        item = m.decode(a)["items"][0]
        m.brief(b, item)
        codes = [
            row.get("code") for row in item["rows"] if row.get("severity") == "error"
        ]
        require(codes == (["SPX-T205"] if i % 2 else []), "diagnostic drift")
        full.append(a)
        brief.append(b)
    return full, brief


def exchange(compiler, work, env, frames, expected, full):
    require(len(frames) == len(expected) == COUNT, "incomplete request history")
    argv = [str(compiler), "check", "--edits-json", "--multi"]
    if full:
        argv.append("--full")
    replies, times = [], []
    start = time.monotonic_ns()
    with subprocess.Popen(
        argv,
        cwd=work,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
    ) as p:
        try:
            for i, frame in enumerate(frames):
                if i:
                    start = time.monotonic_ns()
                require(frame.endswith(b"\n") and len(frame) < 8192, "request framing")
                require(p.stdin.write(frame) == len(frame), "short request")
                data = bytearray()
                while not data.endswith(b"\n"):
                    left = m.TIMEOUT - (time.monotonic_ns() - start) / 1e9
                    require(
                        left > 0 and select.select([p.stdout], [], [], left)[0],
                        "reply timeout",
                    )
                    part = os.read(p.stdout.fileno(), 65536)
                    require(
                        part and len(data) + len(part) <= m.LIMIT, "reply limit or EOF"
                    )
                    data.extend(part)
                times.append(time.monotonic_ns() - start)
                replies.append(bytes(data))
                require(replies[-1] == expected[i], "response mismatch")
            p.stdin.close()
            require(
                p.wait(timeout=m.TIMEOUT) == 1
                and not p.stderr.read()
                and not p.stdout.read(),
                "final status or trailing data",
            )
        finally:
            if p.poll() is None:
                p.kill()
                p.wait()
    compare(replies, expected)
    return times


def ailang_checks(ailang, work, env, states):
    replies, times = [], []
    target = work / "probe.ail"
    for i, data in enumerate(states):
        target.write_bytes(data)
        rc, reply, elapsed = m.cold(
            [str(ailang), "check", "--json", target.name], work, env
        )
        require(target.read_bytes() == data, "AILANG file drift")
        doc = json.loads(reply, object_pairs_hook=m.ladder.unique)
        require(
            reply.endswith(b"\n")
            and rc == i % 2
            and doc["file"] == target.name
            and doc["passed"] is (i % 2 == 0)
            and len(doc["errors"]) == doc["error_count"] == i % 2
            and (not i % 2 or "type error" in doc["errors"][0]["message"].lower()),
            "AILANG result drift",
        )
        replies.append(reply)
        times.append(elapsed)
    target.unlink()
    return replies, times


def summaries(trials):
    require(
        len(trials) == 4 and all(len(t) == COUNT for t in trials), "incomplete timings"
    )
    return {str(n): statistics.median(sum(t[:n]) for t in trials) for n in PREFIXES}


def run(compiler, ailang, scratch):
    for path in (compiler, ailang):
        r.resident.regular(path)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=compiler,
        ailang=ailang,
        driver=Path(__file__).resolve(),
        rename=Path(r.__file__),
        session=Path(m.__file__),
        ladder=Path(m.ladder.__file__),
        edits=Path(r.edits.__file__),
        client=Path(r.edits.client.__file__),
        resident=Path(r.resident.__file__),
    )
    pins = {k: m.ladder.file_sha(v) for k, v in files.items()}
    require(
        pins["ailang"]
        == json.loads((m.LADDER / "local.json").read_bytes())["tools"]["ailang"],
        "unexpected AILANG executable",
    )
    spx, frames = history("semaprax")
    ail, _ = history("ailang")
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
        full, brief = baseline(compiler, work, env, spx)
        raw = {name: [] for name in ("ailang", "full", "brief")}
        ail_reference = None
        lanes = list(raw)
        for repeat in range(4):
            for lane in lanes[repeat % 3 :] + lanes[: repeat % 3]:
                if lane == "ailang":
                    replies, times = ailang_checks(ailang, work, env, ail)
                    if ail_reference is None:
                        ail_reference = replies
                    compare(replies, ail_reference)
                else:
                    times = exchange(
                        compiler,
                        work,
                        env,
                        frames,
                        full if lane == "full" else brief,
                        lane == "full",
                    )
                raw[lane].append(times)
    require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    medians = {lane: summaries(trials) for lane, trials in raw.items()}
    crossover = {
        lane: next(
            (n for n in PREFIXES if medians[lane][str(n)] < medians["ailang"][str(n)]),
            None,
        )
        for lane in ("full", "brief")
    }
    return dict(
        schema="semaprax.feedback-latency.v1",
        tools=pins,
        source_sha256={
            "semaprax": [m.sha(v) for v in spx],
            "ailang": [m.sha(v) for v in ail],
        },
        frame_sha256=[m.sha(v) for v in frames],
        reply_sha256={
            "full": [m.sha(v) for v in full],
            "brief": [m.sha(v) for v in brief],
            "ailang": [m.sha(v) for v in ail_reference],
        },
        wall_ns=raw,
        median_prefix_ns=medians,
        first_lower_prefix=crossover,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            run(args.compiler, args.ailang, args.scratch), sort_keys=True, indent=2
        )
    )
