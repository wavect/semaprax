#!/usr/bin/env python3
"""Compare fresh verification with a persistent SEMAPRAX contract session."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import selectors
import shutil
import subprocess
import sys
import threading
import time

HERE = Path(__file__).resolve().parent
LIMIT = 4 * 1024 * 1024


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def rss_tree(pid):
    """Sample summed resident KiB for the process and its live descendants."""
    try:
        result = subprocess.run(
            ["ps", "-axo", "pid=,ppid=,rss="],
            capture_output=True,
            timeout=2,
            check=True,
        )
        rows = [tuple(map(int, line.split())) for line in result.stdout.splitlines()]
        descendants = {pid}
        while True:
            more = descendants | {p for p, parent, _ in rows if parent in descendants}
            if more == descendants:
                return sum(rss for p, _, rss in rows if p in descendants)
            descendants = more
    except (OSError, ValueError, subprocess.SubprocessError):
        return None


class Meter:
    def __init__(self, pid):
        self.pid, self.peak, self.stop = pid, None, threading.Event()
        self.thread = threading.Thread(target=self.sample, daemon=True)
        self.thread.start()

    def sample(self):
        while not self.stop.is_set():
            value = rss_tree(self.pid)
            if value is not None:
                self.peak = max(self.peak or 0, value)
            self.stop.wait(0.02)

    def finish(self):
        self.stop.set()
        self.thread.join(timeout=3)
        return self.peak


def reap(process, deadline):
    """Reap exactly once and return the awaited process's kernel high-water RSS in KiB."""
    while True:
        pid, status, usage = os.wait4(process.pid, os.WNOHANG)
        if pid:
            process.returncode = os.waitstatus_to_exitcode(status)
            # Darwin reports bytes; Linux reports KiB.
            return (
                (usage.ru_maxrss + 1023) // 1024
                if sys.platform == "darwin"
                else usage.ru_maxrss
            )
        if time.monotonic() >= deadline:
            raise ValueError("process deadline exceeded")
        time.sleep(0.002)


def kill_and_reap(process):
    if process.returncode is None:
        try:
            os.killpg(process.pid, 9)
        except ProcessLookupError:
            pass
        reap(process, time.monotonic() + 10)


def fresh(argv, timeout):
    start = time.monotonic_ns()
    deadline = time.monotonic() + timeout
    p = subprocess.Popen(
        argv, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True
    )
    meter = Meter(p.pid)
    output = [bytearray(), bytearray()]
    try:
        with selectors.DefaultSelector() as selector:
            for index, pipe in enumerate((p.stdout, p.stderr)):
                selector.register(pipe, selectors.EVENT_READ, index)
            while selector.get_map():
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise ValueError("verification timed out")
                for key, _ in selector.select(remaining):
                    chunk = os.read(key.fileobj.fileno(), 65536)
                    if not chunk:
                        selector.unregister(key.fileobj)
                        key.fileobj.close()
                    else:
                        output[key.data].extend(chunk)
                        if len(output[key.data]) > LIMIT:
                            raise ValueError("output exceeds limit")
        highwater = reap(p, deadline)
        elapsed = time.monotonic_ns() - start
        return (
            p.returncode,
            bytes(output[0]),
            bytes(output[1]),
            elapsed,
            meter.peak,
            highwater,
        )
    finally:
        kill_and_reap(p)
        meter.finish()


def line_with_deadline(stream, timeout):
    deadline = time.monotonic() + timeout
    data = bytearray()
    with selectors.DefaultSelector() as selector:
        selector.register(stream, selectors.EVENT_READ)
        while len(data) <= LIMIT:
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not selector.select(remaining):
                raise ValueError("session reply timed out")
            chunk = os.read(stream.fileno(), min(65536, LIMIT + 1 - len(data)))
            if not chunk:
                raise ValueError("session closed before reply")
            data += chunk
            if b"\n" in chunk:
                if (
                    len(data) > LIMIT
                    or data.count(b"\n") != 1
                    or not data.endswith(b"\n")
                ):
                    raise ValueError("invalid session framing")
                return bytes(data)
    raise ValueError("session reply exceeds limit")


def sample(ns, rss, raw, status, highwater=None):
    return {
        "wall_ns": ns,
        "peak_rss_kib_sampled": rss,
        "leader_peak_rss_kib_wait4": highwater,
        "output_sha256": digest(raw),
        "status": status,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--ailang", required=True, type=Path)
    parser.add_argument(
        "--ailang-wrapper",
        type=Path,
        help="trusted shell script to run the AILANG command",
    )
    parser.add_argument("--python", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--timeout", type=int, default=60)
    args = parser.parse_args()
    if sys.platform not in ("darwin", "linux") or not hasattr(os, "wait4"):
        raise ValueError("wait4 RSS accounting unavailable on this platform")
    if not 1 <= args.rounds <= 100 or not 1 <= args.timeout <= 300:
        raise ValueError("invalid rounds or timeout")
    compiler, ailang = (p.resolve(strict=True) for p in (args.compiler, args.ailang))
    # Preserve the selected virtual environment.
    python = args.python.absolute()
    executables = dict(
        compiler=compiler,
        ailang=ailang,
        python=python,
        z3=Path(shutil.which("z3") or "z3"),
    )
    prefix = []
    if args.ailang_wrapper:
        executables["wrapper"] = args.ailang_wrapper.absolute()
        prefix = ["bash", str(executables["wrapper"])]

    def tools():
        ids = {}
        for name, path in executables.items():
            with path.open("rb") as stream:
                ids[name] = (
                    "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()
                )
        return ids

    identities = tools()
    scratch = args.scratch.resolve(strict=True)
    if not scratch.is_dir() or any(scratch.iterdir()):
        raise ValueError("scratch must be an empty directory")
    spx_full = (HERE / "square.spx").read_bytes()
    ail_full = (HERE / "square.ail").read_bytes()
    spx_part = b'@id("square.unconstrained")\nfn unconstrained(d: Input) -> i64\n    ensures result >= 0\n{\n    d.count * d.count\n}\n\n'
    ail_part = b"export pure func unconstrained(d: Input) -> int\n  ensures { result >= 0 }\n{ d.count * d.count }\n"
    if spx_full.count(spx_part) != 1 or ail_full.count(ail_part) != 1:
        raise ValueError("square fixture drift")
    variants = [
        (spx_full.replace(spx_part, b""), ail_full.replace(ail_part, b""), "proved"),
        (spx_full, ail_full, "refuted"),
        (spx_full.replace(spx_part, b""), ail_full.replace(ail_part, b""), "proved"),
    ]
    spx_path, ail_path = scratch / "square.spx", scratch / "square.ail"
    work = scratch / "work"
    work.mkdir()
    command = [
        str(compiler),
        "verify",
        "--contracts",
        str(spx_path),
        "--solver",
        str(python),
        "--scratch",
        str(work),
        "--full",
    ]
    samples = []
    stderr_path = scratch / "session.stderr"
    solver_id = None
    with stderr_path.open("w+b") as stderr:
        for round_no in range(args.rounds):
            session = None
            try:
                for name, (spx, ail, expected) in zip(
                    ("bounded", "overflow", "repaired"), variants, strict=True
                ):
                    spx_path.write_bytes(spx)
                    ail_path.write_bytes(ail)
                    commands = {
                        "ailang": prefix
                        + [
                            str(ailang),
                            "verify",
                            "--json",
                            "--strict",
                            "--int-model=int64",
                            str(ail_path),
                        ],
                        "standalone": command,
                        "session": None,
                    }
                    runs = {}
                    # Rotate presentation order. The first request includes
                    # worker launch and its one-time Python/Z3 setup.
                    order = list(commands)
                    step = (len(samples) // 3 + len(samples) % 3) % 3
                    order = order[step:] + order[:step]
                    for lane in order:
                        if lane != "session":
                            runs[lane] = fresh(commands[lane], args.timeout)
                            continue
                        request = (digest(spx) + "\n").encode("ascii")
                        start = time.monotonic_ns()
                        if session is None:
                            session = subprocess.Popen(
                                command + ["--session"],
                                stdin=subprocess.PIPE,
                                stdout=subprocess.PIPE,
                                stderr=stderr,
                                start_new_session=True,
                            )
                            session_meter = Meter(session.pid)
                        session.stdin.write(request)
                        session.stdin.flush()
                        reply = line_with_deadline(session.stdout, args.timeout)
                        session_ns = time.monotonic_ns() - start
                        session_peak = session_meter.peak
                    a_code, a_out, a_err, a_ns, a_rss, a_high = runs["ailang"]
                    s_code, s_out, s_err, s_ns, s_rss, s_high = runs["standalone"]
                    a_report, s_report = json.loads(a_out), json.loads(s_out)
                    a_expected = (
                        "verified" if expected == "proved" else "counterexample"
                    )
                    broken = expected == "refuted"
                    if (
                        a_code != int(broken)
                        or a_report["outcome"] != a_expected
                        or a_report["numeric_model"]["int_overflow"] != "checked"
                        or a_report["verified"] != 1
                        or a_report["counterexample"] != int(broken)
                        or a_report["obligations"] != 1 + int(broken)
                        or (
                            broken
                            and not any(
                                r.get("reason_code") == "int_overflow"
                                for r in a_report["results"]
                            )
                        )
                    ):
                        raise ValueError("AILANG verdict mismatch")
                    if (
                        s_code != (3 if broken else 0)
                        or s_report["status"] != expected
                        or s_report["source"] != digest(spx)
                        or s_report["compiler"] != identities["compiler"]
                        or s_err
                        or reply != s_out
                    ):
                        raise ValueError(
                            "SEMAPRAX verdict, input or session receipt mismatch"
                        )
                    rows = {r["id"]: r for r in s_report["analysis"]["functions"]}
                    if (
                        len(rows) != 1 + int(broken)
                        or rows["square.bounded"]["status"] != "proved"
                    ):
                        raise ValueError("wrong proof coverage")
                    if broken:
                        witness = rows["square.unconstrained"]["witness"]["replay"]
                        if (
                            witness["mode"],
                            witness["status"]["domain_id"],
                            witness["status"]["code"],
                        ) != ("interpreter_trace", "semaprax.arithmetic.v1", 3):
                            raise ValueError(
                                "expected replayed multiplication overflow"
                            )
                    if spx_path.read_bytes() != spx or ail_path.read_bytes() != ail:
                        raise ValueError("fixture drift")
                    fingerprint = digest(
                        json.dumps(s_report["tools"], sort_keys=True).encode()
                    )
                    if solver_id is not None and solver_id != fingerprint:
                        raise ValueError("solver or tool identity changed")
                    solver_id = fingerprint
                    samples.append(
                        {
                            "round": round_no + 1,
                            "edit": name,
                            "order": order,
                            "source": {"semaprax": digest(spx), "ailang": digest(ail)},
                            "ailang": sample(a_ns, a_rss, a_out, a_expected, a_high),
                            "standalone": sample(s_ns, s_rss, s_out, expected, s_high),
                            "session": sample(
                                session_ns, session_peak, reply, expected
                            ),
                            "stderr_sha256": {
                                "ailang": digest(a_err),
                                "standalone": digest(s_err),
                            },
                        }
                    )
                session.stdin.close()
                # Wait for EOF before reaping so a descendant retaining the pipe
                # cannot make the leader's process-group identity reusable.
                deadline = time.monotonic() + args.timeout
                with selectors.DefaultSelector() as selector:
                    selector.register(session.stdout, selectors.EVENT_READ)
                    if not selector.select(max(0, deadline - time.monotonic())):
                        raise ValueError("session EOF timed out")
                    if os.read(session.stdout.fileno(), 1):
                        raise ValueError("unexpected session output")
                session_high = reap(session, deadline)
                if session.returncode or any(work.iterdir()):
                    raise ValueError("session EOF or scratch cleanup failed")
                for item in samples[-len(variants) :]:
                    item["session"]["leader_peak_rss_kib_wait4"] = session_high
            finally:
                if session is not None:
                    kill_and_reap(session)
                    session_meter.finish()
    if identities != tools() or stderr_path.stat().st_size:
        raise ValueError("tool drift or unexpected session stderr")
    print(
        json.dumps(
            {
                "schema": "semaprax.contract-session-benchmark.v1",
                "tools": identities,
                "solver_inventory_sha256": solver_id,
                "session_stderr_sha256": digest(stderr_path.read_bytes()),
                "rss_method": "sampled summed live process tree; wait4 returns rusage for the directly awaited process, not a simultaneous sum; session peaks are cumulative within each round",
                "samples": samples,
            },
            separators=(",", ":"),
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(str(error), file=sys.stderr)
        sys.exit(2)
