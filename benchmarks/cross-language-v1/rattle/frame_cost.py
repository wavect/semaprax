"""Replay small real service replies in prefilled pipes, isolating frame extraction."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import select
import subprocess
import sys
import time
import tomllib

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rattle.common import require
from rattle.edit_matrix import change
from rattle.refresh import PROJECT, compiler_hash, session
from rattle.latency import nearest_rank
from rattle.service_io import Frames, MAX_REPLY, Ticket, decode


def capture(exe):
    manifest = (PROJECT / "semaprax.toml").read_text()
    with session(exe) as (_, base, _):
        pass
    calls = [dict(jsonrpc="2.0", id=1, method="workspace/open", params={})]
    for index, edit in enumerate(("malformed", "shared"), 2):
        sources = []
        for name in tomllib.loads(manifest)["sources"]:
            src = (PROJECT / name).read_text()
            sources.append(dict(path=name, source=change(src, edit) if name == "src/core.spx" else src))
        params = dict(expected_workspace_revision=base, manifest=manifest, sources=sources)
        calls.append(dict(jsonrpc="2.0", id=index, method="workspace/refresh", params=params))
    wire = b"".join(json.dumps(call).encode() + b"\n" for call in calls)
    result = subprocess.run(
        [exe, "service", PROJECT],
        input=wire,
        capture_output=True,
        timeout=30,
        check=True,
        env={"LC_ALL": "C"},
    )
    replies = result.stdout.splitlines(keepends=True)
    require(not result.stderr and len(replies) == 3, "unexpected_capture")
    for serial, frame in enumerate(replies, 1):
        ticket = Ticket(serial, None if serial == 1 else base, 0, 0, 0)
        reply = decode(frame, ticket)
        require(frame.endswith(b"\n") and ("error" in reply) == (serial == 2), "unexpected_capture")
    return dict(zip(("open", "malformed", "shared"), replies, strict=True))


def read_once(frame, mode):
    read, write = os.pipe()
    with os.fdopen(read, "rb", buffering=0) as stream, os.fdopen(write, "wb", buffering=0) as writer:
        os.set_blocking(write, False)
        require(writer.write(frame) == len(frame), "fixture_exceeds_pipe_capacity")
        # Keep the writer open as in the actual service. Only framing is timed.
        if mode == "previous":
            start = time.monotonic_ns()
            if not select.select([stream], [], [], 30)[0]:
                raise TimeoutError("legacy read")
            data = stream.readline(MAX_REPLY)
        else:
            reader = Frames(read)
            start = time.monotonic_ns()
            data = reader.read(start + 30_000_000_000)
        elapsed = time.monotonic_ns() - start
        require(data == frame, "frame_replay_mismatch")
        return elapsed


def compare(frame):
    order = ("previous", "chunked")
    pairs = []
    for i in range(31):
        arms = order if i % 2 else reversed(order)
        pairs.append({arm: read_once(frame, arm) for arm in arms})
    measured = pairs[1:]
    summary = {}
    for arm in order:
        ns = sorted(p[arm] for p in measured)
        summary[arm] = dict(p50_ns=nearest_rank(ns, 50), p95_ns=nearest_rank(ns, 95))
    return dict(
        bytes=len(frame),
        sha256=hashlib.sha256(frame).hexdigest(),
        warmup=pairs[0],
        pairs=measured,
        summary=summary,
    )


def run(exe):
    return dict(
        schema="semaprax.service-frame-cost.v1",
        compiler_sha256=compiler_hash(exe),
        host=[platform.system(), platform.release(), platform.machine(), platform.python_version()],
        units="nanoseconds",
        order="previous first on odd indices, warmup index zero",
        scope="prefilled pipe through LF, excludes JSON decoding and compiler execution",
        cases={name: compare(frame) for name, frame in capture(exe).items()},
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    print(json.dumps(run(parser.parse_args().compiler.resolve(strict=True)), indent=2))
