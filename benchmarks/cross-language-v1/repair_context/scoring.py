"""One offline scoring worker per model request. No source on the command line."""
from __future__ import annotations

import json
import os
from pathlib import Path
import resource
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import CheckedFailure, MAX_OUTPUT_BYTES, PINNED_TOKENIZERS, TokenCounter

MAX_RSS = 512 * 1024 * 1024
WALL_SECONDS = 12


def _worker() -> None:
    # Preserve stricter host limits. Darwin does not enforce RLIMIT_AS.
    budgets = [(resource.RLIMIT_CPU, 8)]
    if sys.platform.startswith("linux"):
        budgets.append((resource.RLIMIT_AS, MAX_RSS))
    for kind, requested in budgets:
        soft, hard = resource.getrlimit(kind)
        resource.setrlimit(kind, (requested if soft == resource.RLIM_INFINITY else min(requested, soft), hard))
    name, *sizes = sys.argv[1:]
    if not 1 <= len(sizes) <= 2 or any(not 0 <= int(n) <= MAX_OUTPUT_BYTES for n in sizes):
        raise ValueError("outside scoring profile")
    counter = TokenCounter()
    try:
        identity = counter.identity(name)
        counts = []
        for n in sizes:
            data = sys.stdin.buffer.read(int(n))
            if len(data) != int(n):
                raise ValueError("truncated request")
            counts.append(counter.count(data, name))
        result = dict(identity=identity, counts=counts, hits=counter.memo_hits)
    except CheckedFailure as error:
        result = dict(refused=error.reason)
    print(json.dumps(result))


def _rss(pid: int) -> int:
    if sys.platform.startswith("linux"):
        pages = Path(f"/proc/{pid}/statm").read_text().split()[1]
        return int(pages) * os.sysconf("SC_PAGE_SIZE")
    return int(subprocess.check_output(
        ["/bin/ps", "-o", "rss=", "-p", str(pid)], timeout=1)) * 1024


def measure(requests: dict[str, bytes], name: str) -> dict:
    args = [sys.executable, "-I", "-B", str(Path(__file__).resolve()), name,
            *(str(len(data)) for data in requests.values())]
    env = {k: os.environ[k] for k in ("TMPDIR", "TIKTOKEN_CACHE_DIR", "DATA_GYM_CACHE_DIR") if k in os.environ}
    with tempfile.TemporaryFile() as inputs, tempfile.TemporaryFile() as output:
        for data in requests.values():
            inputs.write(data)
        inputs.seek(0)
        deadline = time.monotonic() + WALL_SECONDS
        with subprocess.Popen(args, stdin=inputs, stdout=output, stderr=subprocess.DEVNULL, env=env) as proc:
            try:
                while proc.poll() is None:
                    try:
                        rss = _rss(proc.pid)
                    except (OSError, ValueError, IndexError, subprocess.SubprocessError):
                        if proc.poll() is not None:
                            break
                        raise CheckedFailure("scoring_monitor", "cannot measure scorer")
                    if rss > MAX_RSS or time.monotonic() > deadline:
                        raise CheckedFailure("scoring_budget", "scorer exceeded budget")
                    time.sleep(0.025)
            finally:
                if proc.poll() is None:
                    proc.kill()
            if proc.returncode != 0:
                raise CheckedFailure("scoring_worker", "scorer exited early")
        output.seek(0)
        return json.loads(output.read(4096))


class BoundedCounter:
    """Expose the same interface as the in-process measurement counter."""

    def __init__(self, requests: dict[str, bytes]) -> None:
        self.requests = requests
        self.memo_hits = 0

    def identity(self, name: str) -> dict:
        try:
            result = measure(self.requests, name)
            if "refused" in result:
                raise CheckedFailure(result["refused"], "scorer refused")
            identity = result["identity"]
            if identity["name"] != name or identity["vocabulary_fingerprint"] != PINNED_TOKENIZERS[name]:
                raise ValueError("wrong vocabulary")
            self.counts = dict(zip(self.requests.values(), result["counts"], strict=True))
            if any(type(n) is not int or not 0 <= n <= len(data) for data, n in self.counts.items()):
                raise ValueError("invalid count")
            self.memo_hits = result["hits"]
            return identity
        except (OSError, ValueError, TypeError, KeyError, subprocess.SubprocessError) as error:
            raise CheckedFailure("scoring_worker", "scorer unavailable") from error

    def count(self, data: bytes, name: str) -> int:
        return self.counts[data]


if __name__ == "__main__":
    _worker()
