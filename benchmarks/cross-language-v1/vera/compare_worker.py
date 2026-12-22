"""Cross-check every resident response against the production CLI in a clean cwd."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fast_trial as trial
import preview_worker
import review
from regression import require, file_digest


def crosscheck(cli, work, op, source, function, args, reply):
    require(op in ("graph", "interpret", "trace"), "unexpected command")
    if op == "graph":
        cmd = ["graph", "snapshot.spx"]
    else:
        cmd = ["interpret", "probe.spx", "--function", function]
        if op == "trace":
            cmd.append("--contract-trace")
        for value in args:
            cmd.extend(["--arg", value])
    with (
        tempfile.TemporaryDirectory(dir=work) as fresh,
        tempfile.TemporaryFile(dir=work) as out,
    ):
        path = Path(fresh) / cmd[1]
        path.write_bytes(source)
        result = subprocess.run(
            [cli, *cmd],
            cwd=fresh,
            env={"LC_ALL": "C"},
            timeout=60,
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=subprocess.PIPE,
        )
        out.seek(0)
        data = out.read(review.MAX_GRAPH + 1)
        require(
            not result.stderr
            and path.read_bytes() == source
            and len(data) <= review.MAX_GRAPH,
            "CLI drift",
        )
        require((result.returncode, data) == reply, "CLI and worker disagree")
    return dict(
        op=op,
        source=review.digest(source),
        invocation=cmd,
        status=result.returncode,
        output=review.digest(data),
        bytes=len(data),
    )


def case(cli, worker, scratch, name):
    values = trial.prior.sources("semaprax", name)
    saved = trial.reference()[name]
    trial.check_sources(saved, values, trial.prior.sources("vera", name))
    original = preview_worker._Worker.exchange
    rows = []

    def checked(self, op, source, function="", args=()):
        reply = original(self, op, source, function, args)
        rows.append(crosscheck(cli, scratch, op, source, function, args, reply))
        return reply

    with tempfile.TemporaryDirectory(dir=scratch) as root:
        base = values["unchanged"]
        path = Path(root) / "before.spx"
        path.write_bytes(base)
        with (
            patch.object(preview_worker._Worker, "exchange", checked),
            trial.preview_session.Session.open_resident(worker, path, Path(root)) as (
                session,
                _,
            ),
        ):
            replies = session.preview_batch(
                trial.batch.packets(base, list(values.values()))
            )
        baseline = rows.pop(0)
        require(
            baseline["op"] == "graph" and baseline["source"] == review.digest(base),
            "worker baseline drift",
        )
        codes = [status for status, _ in replies]
        require(
            codes == saved["decisions"] and path.read_bytes() == base,
            "decision or baseline drift",
        )
    require(
        [r["op"] for r in rows if r["op"] != "graph"] == ["interpret", "trace"],
        "missing witness",
    )
    require(
        sum(r["op"] == "graph" for r in rows) == len(set(values.values())),
        "missing graph",
    )
    require(
        {review.digest(v) for v in values.values()}
        <= {r["source"] for r in [baseline, *rows] if r["op"] == "graph"},
        "coverage drift",
    )
    return dict(decisions=codes, baseline=baseline, requests=rows)


def run(cli, worker, library, scratch):
    require(
        all(p.is_absolute() and p.is_file() for p in (cli, worker, library))
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute paths required",
    )
    require(
        not cli.samefile(worker) and file_digest(cli) != file_digest(worker),
        "independent CLI required",
    )

    def pins():
        return dict(
            trial.pins(worker, library, True),
            cli=file_digest(cli),
            comparison=file_digest(Path(__file__)),
        )

    tools = pins()
    cases = {
        name: case(cli, worker, scratch, name) for name in ("repeated", "distinct")
    }
    require(tools == pins(), "tool drift")
    return dict(
        schema="semaprax.preview-worker-comparison.v1",
        authority="none",
        tools=tools,
        cases=cases,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("cli", "worker", "library", "scratch", "lsp-dir"):
        parser.add_argument("--" + name, required=True, type=Path)
    options = parser.parse_args()
    require(
        options.lsp_dir.is_absolute() and options.lsp_dir.is_dir(),
        "absolute LSP folder required",
    )
    sys.path.append(str(options.lsp_dir))
    tempfile.tempdir = str(options.scratch)
    sys.stdout.buffer.write(
        review.encode(
            run(options.cli, options.worker, options.library, options.scratch)
        )
    )
