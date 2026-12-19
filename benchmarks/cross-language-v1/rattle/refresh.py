"""Measure the same workspace refresh with and without process reuse. Python 3.11+."""
import argparse
from contextlib import contextmanager
import hashlib
import json
from pathlib import Path
import platform
import select
import subprocess
import sys
import time
import tomllib

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rattle.latency import _component_stats

PROJECT = Path(__file__).resolve().parents[3] / "examples/calculator-project"


def rpc(proc, method, params):
    start = time.monotonic_ns()
    body = json.dumps(dict(jsonrpc="2.0", id=1, method=method, params=params)).encode() + b"\n"
    serialized = time.monotonic_ns()
    proc.stdin.write(body)
    proc.stdin.flush()
    if not select.select([proc.stdout], [], [], 30)[0]:
        raise TimeoutError(method)
    raw = proc.stdout.readline(4 << 20)
    end = time.monotonic_ns()
    reply = json.loads(raw)
    if reply.get("id") != 1 or "result" not in reply or reply["result"]["authority"] is not False:
        raise RuntimeError(reply.get("error", "unexpected service reply"))
    return reply["result"], {"serialize": (serialized-start)//1000, "roundtrip": (end-serialized)//1000,
                             "total": (end-start)//1000}


@contextmanager
def session(exe, project=PROJECT):
    start = time.monotonic_ns()
    with subprocess.Popen([exe, "service", project], env={"LC_ALL": "C"},
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0) as proc:
        try:
            opened, _ = rpc(proc, "workspace/open", {})
            yield proc, opened["workspace_revision"], (time.monotonic_ns()-start)//1000
            proc.stdin.close()
            if proc.wait(timeout=10):
                raise RuntimeError("service failed")
        finally:
            if proc.poll() is None:
                proc.kill()


def run(exe):
    manifest = (PROJECT / "semaprax.toml").read_text()
    original = [{"path": p, "source": (PROJECT/p).read_text()} for p in tomllib.loads(manifest)["sources"]]
    edits = []
    with session(exe) as (warm, revision, setup):
        for i in range(31):
            sources = [dict(x) for x in original]
            core = next(x for x in sources if x["path"] == "src/core.spx")
            core["source"] = core["source"].replace("left + right", f"left + right + {i+1}")
            params = dict(manifest=manifest, sources=sources)
            with session(exe) as (cold, initial, initialization):
                replies, times = {}, {}
                arms = [("retained", warm, revision), ("fresh", cold, initial)]
                for key, proc, base in (arms if i % 2 else reversed(arms)):
                    result, times[key] = rpc(proc, "workspace/refresh",
                                             dict(params, expected_workspace_revision=base))
                    replies[key] = [result[k] for k in ("project_revision","workspace_revision","image_digest")]
                if replies["fresh"] != replies["retained"] or replies["fresh"][1] in (initial, revision):
                    raise ValueError(f"fresh and retained revisions differ or edit did not land at {i}")
                revision = replies["retained"][1]
                edits.append(dict(index=i, initialization=initialization, **times, revision=revision))
    measured = edits[1:]
    components = {"fresh_startup": [r["initialization"] for r in measured],
                  "fresh_including_startup": [r["initialization"]+r["fresh"]["total"] for r in measured]}
    for arm in ("fresh", "retained"):
        for key in ("serialize", "roundtrip", "total"):
            components[arm+"_"+key] = [r[arm][key] for r in measured]
    return {"schema": "semaprax.refresh-benchmark.v1", "operation": "workspace/refresh shared helper",
            "host": [platform.system(), platform.release(), platform.machine()],
            "compiler_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
            "units": "microseconds", "retained_setup": setup, "warmup": edits[0], "samples": measured,
            "summary": {k: _component_stats(v, "warm") for k,v in components.items()},
            "publication_authority": False}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    print(json.dumps(run(parser.parse_args().compiler.resolve(strict=True)), indent=2))
