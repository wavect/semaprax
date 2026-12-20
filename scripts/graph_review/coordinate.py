"""Plan, join and replay four fixed read-only compiler review tasks."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import api_diff  # noqa: E402
import impact  # noqa: E402
import review  # noqa: E402

SIDES = ("before", "after")
DEPENDENCIES = {"before": (), "after": (), "interface": SIDES, "impact": SIDES}
LIMIT = 16384
ATTEMPTS = 2
MODULES = (
    "coordinate",
    "review",
    "policy",
    "impact",
    "api_diff",
    "divisors",
    "clauses",
)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def fingerprint(compiler, before, after, target, root):
    require(compiler.is_absolute() and compiler.is_file(), "absolute compiler required")
    require(
        all(type(s) is str and 0 < len(s.encode()) <= 4096 for s in (target, root)),
        "invalid selector",
    )
    with compiler.open("rb") as f:
        binary = "sha256:" + hashlib.file_digest(f, "sha256").hexdigest()
    sources = {
        key: review.read(p, review.MAX_SOURCE)
        for key, p in zip(SIDES, (before, after), strict=True)
    }
    tools = {
        name: review.digest(
            review.read(Path(__file__).with_name(name + ".py"), review.MAX_SOURCE)
        )
        for name in MODULES
    }
    inputs = dict(
        compiler=binary,
        tools=tools,
        target=target,
        root=root,
        **{k: review.digest(v) for k, v in sources.items()},
    )
    return inputs, sources


class Run:
    def __init__(self, compiler, inputs, sources):
        self.compiler = compiler
        self.inputs = inputs
        self.sources = sources
        self.graphs = {}
        self.jobs = {}

    def state(self, name):
        if name in self.jobs:
            return self.jobs[name]["state"]
        return (
            "ready"
            if all(
                self.jobs.get(p, {}).get("state") == "done" for p in DEPENDENCIES[name]
            )
            else "blocked"
        )

    def run(self, name, retry=False):
        require(name in DEPENDENCIES, "unknown task")
        require(self.state(name) == ("failed" if retry else "ready"), "task not ready")
        n = self.jobs.get(name, {}).get("attempts", 0) + 1
        require(n <= ATTEMPTS, "retry limit reached")
        try:
            self.jobs[name] = dict(state="done", **self.compute(name))
        except (ValueError, subprocess.TimeoutExpired, RecursionError, KeyError) as err:
            self.jobs[name] = dict(
                state="failed",
                attempts=n,
                reason="timeout"
                if isinstance(err, subprocess.TimeoutExpired)
                else "review_refused",
            )

    def compute(self, name):
        binary = self.inputs["compiler"]
        if name in SIDES:
            data, actual = review.compile_snapshot(self.compiler, self.sources[name])
            if actual != binary:
                raise RuntimeError("compiler identity changed")
            snap, _, _ = impact.checked(data, self.sources[name], binary)
            self.graphs[name] = data
            return dict(output=review.digest(data), revision=snap["revision"])
        pair = tuple(v for k in SIDES for v in (self.graphs[k], self.sources[k]))
        roots = review.encode([self.inputs["root"]])
        if name == "interface":
            wire = api_diff.compare(
                *pair, binary, review.encode([self.inputs["target"]]), roots
            )
        else:
            wire = impact.compare(*pair, binary, roots)
        report = json.loads(wire)
        return dict(
            output=review.digest(wire),
            changes=len(report["changes"]),
            selected=report["roots"][0]["selected"],
        )

    def receipt(self):
        rows = {
            k: dict(needs=list(deps), **self.jobs.get(k, dict(state=self.state(k))))
            for k, deps in DEPENDENCIES.items()
        }
        state = (
            "failed"
            if any(r["state"] == "failed" for r in rows.values())
            else "complete"
            if all(r["state"] == "done" for r in rows.values())
            else "pending"
        )
        wire = review.encode(
            dict(
                schema="semaprax.review-coordination.v1",
                authority="none",
                inputs=self.inputs,
                jobs=rows,
                state=state,
            )
        )
        require(len(wire) <= LIMIT, "receipt exceeds bound")
        return wire, {"complete": 0, "pending": 3, "failed": 4}[state]

    def join(self, wires, retry=None):
        """Recompute every claimed job. Only opaque inputs and fixed task names enter the scheduler."""
        require(len(wires) <= 2, "at most two receipts")
        for wire in wires:
            require(len(wire) <= LIMIT, "receipt exceeds bound")
            prior = json.loads(wire)
            require(
                type(prior) is dict
                and prior.get("inputs") == self.inputs
                and type(prior.get("jobs")) is dict,
                "stale inputs",
            )
            branch = Run(self.compiler, self.inputs, self.sources)
            for key in DEPENDENCIES:
                row = prior["jobs"][key]
                require(type(row) is dict, "invalid job")
                if row.get("state") in ("failed", "done"):
                    if key == retry and row["state"] == "failed":
                        # Only a failure marker may be consumed as a retry request.
                        # It supplies no work product, command or success credit.
                        require(
                            branch.state(key) == "ready"
                            and row.get("reason") in ("timeout", "review_refused")
                            and row.get("attempts") == 1,
                            "invalid retry request",
                        )
                        branch.jobs[key] = dict(
                            state="failed", reason=row["reason"], attempts=1
                        )
                    else:
                        branch.run(key)
                        if row.get("attempts") == 2:
                            branch.run(key, retry=True)
            require(branch.receipt()[0] == wire, "receipt replay failed")
            for key, row in branch.jobs.items():
                require(
                    key not in self.jobs or self.jobs[key] == row,
                    "conflicting observations",
                )
            self.jobs.update(branch.jobs)
            self.graphs.update(branch.graphs)


def coordinate(
    compiler,
    before,
    after,
    target,
    root,
    scratch,
    receipts=(),
    step=None,
    retry=None,
    drain=False,
):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    require(len(receipts) <= 2, "too many receipts")
    require(sum((step is not None, retry is not None, drain)) <= 1, "ambiguous action")
    args = (compiler, before, after, target, root)
    inputs, sources = fingerprint(*args)
    wires = [review.read(p, LIMIT) for p in receipts]
    prev = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        run = Run(compiler, inputs, sources)
        run.join(wires, retry)
        if step is not None:
            run.run(step)
        elif retry is not None:
            run.run(retry, retry=True)
        elif drain:
            for name in DEPENDENCIES:
                if run.state(name) == "ready":
                    run.run(name)
        result = run.receipt()
        require(
            fingerprint(*args) == (inputs, sources)
            and wires == [review.read(p, LIMIT) for p in receipts],
            "input drift",
        )
        return result
    finally:
        tempfile.tempdir = prev


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    for name in ("target", "root"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument(
        "--resume", type=Path, action="append", default=[], dest="receipts"
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--step", choices=DEPENDENCIES)
    mode.add_argument("--retry", choices=DEPENDENCIES)
    mode.add_argument("--drain", action="store_true")
    try:
        wire, status = coordinate(**vars(parser.parse_args()))
    except (
        ValueError,
        OSError,
        KeyError,
        TypeError,
        RuntimeError,
        RecursionError,
    ) as e:
        print(f"review coordination refused: {e}", file=sys.stderr)
        return 1
    sys.stdout.buffer.write(wire)
    return status


if __name__ == "__main__":
    raise SystemExit(main())
